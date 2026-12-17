"""Opt-in integration smoke using Studio's real Tk event loop and Blender installation."""
import os
import time

import pytest


@pytest.mark.skipif(os.environ.get("APS_TEST_BLENDER") != "1", reason="requires Tk and Blender")
def test_workspace_to_cycles(monkeypatch, tmp_path):
    start = time.perf_counter()
    monkeypatch.setenv("APS_TEST_HEADLESS","1")
    from art_pipeline_suite.app import ArtPipelineSuiteApp
    from rust_engine_mcp import design_study
    from rust_engine_mcp import studio_projects
    monkeypatch.setattr(studio_projects, "repo_root", lambda:tmp_path)

    app = ArtPipelineSuiteApp()
    errors = []
    app.report_callback_exception = lambda typ, value, tb: errors.append(value)
    lab = app._lab

    def wait(predicate, seconds=15):
        deadline = time.perf_counter()+seconds
        while not predicate():
            app.update()
            assert not errors, errors
            assert time.perf_counter()<deadline, lab.trace.get()
            time.sleep(.01)

    try:
        assert not app._tools_ready
        assert lab.section == "Library"
        monkeypatch.setattr(lab,"ask_name",lambda kind:"Courtyard test")
        lab.new_design("Building")
        wait(lambda: not lab.running)
        assert lab.current and lab.visible_key == lab.preview_key()
        print(f"Startup to first image {time.perf_counter()-start:.2f}s")
        lab.pin_button.invoke()
        assert lab.step == "Plan"
        from types import SimpleNamespace
        lab.plan.grid_box = (0,0,40)
        for _ in range(4):
            lab.plan.click(SimpleNamespace(x=12,y=12,num=1))
            lab.plan.grid_box = (0,0,40)
        lab.plan.click(SimpleNamespace(x=12,y=12,num=3))
        assert lab.draft.heights()[0,0] == 7
        assert lab.step == "Plan"
        lab.palette_buttons["Lamp"].invoke()
        lab.paint(0,0)
        lab.palette_buttons["Smokestack"].invoke()
        lab.paint(1,0)
        lab.generate_details()
        assert (1,0,"Smokestack") in lab.draft.features
        lab.select("Building","Lighting")
        lab.vars["sky"].set("Day")
        lab.render.invoke()
        preview = lab.blender
        assert preview.busy
        start = time.perf_counter()
        for i in range(136):
            lab.vars["occupancy"].set(i%101)
        wait(lambda: lab.timer is None and not lab.running)
        assert lab.draft.occupancy == 34 and lab.visible_key == lab.preview_key()
        print(f"136 changes to latest image {time.perf_counter()-start:.2f}s")
        wait(lambda: not preview.busy,135)
        assert preview.frame is not None, preview.status.get()
        assert "Previous render" in preview.status.get()
        assert preview.frame.size == (900,720)
        first = preview.frame.tobytes()
        print(f"First Blender frame {time.perf_counter()-start:.2f}s")
        lab.vars["sky"].set("Night")
        lab.vars["power"].set("Brownout")
        lab.flush()
        preview.view.set("Rear")
        preview.button.invoke()
        wait(lambda: not preview.busy,135)
        assert "Current draft" in preview.status.get(), preview.status.get()
        assert first != preview.frame.tobytes()
        # Re-render the identical camera, geometry and occupancy with only supply changed.
        brownout = preview.frame.tobytes()
        lab.vars["power"].set("Off")
        lab.flush()
        preview.button.invoke()
        wait(lambda: not preview.busy,135)
        assert preview.snapshot[0].power=="Off"
        assert sum(preview.frame.tobytes()) < sum(brownout)
        lab.select("Building","Review & export")
        monkeypatch.setattr(design_study, "repo_root", lambda:tmp_path)
        lab.next.invoke()
        wait(lambda: not lab.busy and not lab.running)
        folder, draft, _ = lab.exports["Building"]
        assert design_study.load_study(folder/"recipe.json") == draft
        assert draft.heights()[0,0] == 7 and draft.sky=="Night"
        assert folder.is_relative_to(tmp_path)
        lab.library()
        assert len(studio_projects.list_projects()) == 1
        lab.toolboxes()
        start = time.perf_counter()
        app.open_tools("buildings",3)
        app.update_idletasks()
        print(f"Production tools ready {time.perf_counter()-start:.2f}s")
        app._open_design_lab()
        assert lab.draft == draft and not app._tools.winfo_manager()
    finally:
        app.destroy()
