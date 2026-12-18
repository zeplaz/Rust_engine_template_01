"""Render design alternatives from a saved review matrix. Run from repository root."""
import json
from pathlib import Path

from chart_style import plt, ranked_barh


def render(matrix, output):
    rows = {r["id"]: r for r in matrix["rows"]}
    data = [rows["perf.debug." + key + "_ms"] for key in ("avg", "p95")]
    if any(r["status"] not in ("pass", "fail") for r in data):
        raise ValueError("Select a debug run with measured average and p95 times")
    labels = ["Mean", "P95"]
    fig, axes = plt.subplots(2, 2, figsize=(12, 5.6), facecolor="#dce2df")
    fig.subplots_adjust(left=.08, right=.97, top=.81, bottom=.09, hspace=.55, wspace=.20)
    fig.text(.035,.91,"FRAME TIME    /    DEBUG", size=17, weight="bold")
    fig.text(.97,.91, matrix["run_id"] + "    /    milliseconds    /    lower is better",
             ha="right", family="monospace")
    a,b,c,d = axes.flat
    ranked_barh(a, list(zip(labels,[r["actual"] for r in data])),
                "00    Existing ranked_barh primitive", xlabel="ms")
    limit = max(max(r["actual"],r["expect"]) for r in data)*2.15 or 1
    for ax,title,bg,ink in [
        (b,"01    OPERATIONS   /   tick = budget","#081010","#5ee0dc"),
        (c,"02    FIELD SHEET   /   measured vs budget","#faf6e9","#233d39"),
        (d,"03    EXCEPTIONS   /   variance from budget","#0c1212","#e9c46a")]:
        ax.set_facecolor(bg)
        ax.set(xlim=(0,limit),ylim=(-.65,1.65),xticks=[],yticks=[])
        ax.set_title(title,loc="left",size=10,family="monospace")
        for spine in ax.spines.values():
            spine.set_visible(False)
        for i,r in enumerate(data):
            y=1-i
            v,t=r["actual"],r["expect"]
            fail=r["status"]=="fail"
            color=("#a33322" if ax is c else "#ff6767") if fail else ink
            ax.text(.03*limit,y,labels[i],color=ink,va="center",weight="bold")
            start=.17*limit
            if ax is b:
                ax.barh(y,v,left=start,height=.16,color=color, hatch="////" if fail else None)
                ax.vlines(start+t,y-.23,y+.23,color="white",lw=2)
                value=f"{v:.2f} / {t:g}"
            elif ax is c:
                ax.plot([start+t,start+v],[y,y],color=color,lw=2)
                ax.scatter(start+t,y,marker="|",s=200,color=ink)
                ax.scatter(start+v,y,color=color,marker="X" if fail else "o")
                value=f"{v:.2f} / {t:g}"
            else:
                ax.text(start,y,r["status"].upper(),va="center",color=color,weight="bold")
                ax.text(.45*limit,y,f"{v:.2f} / {t:g}",va="center",color="#dde6df")
                value=f"{v-t:+.2f} ms"
            ax.text(.97*limit,y,value,ha="right",va="center",color=color,family="monospace")
    fig.savefig(output,dpi=120)
    plt.close(fig)


if __name__ == "__main__":
    render(json.loads(Path("debug_runs/sim_review/matrix.json").read_text(encoding="utf8")),
           "src/dev/artist_chart_study.png")

