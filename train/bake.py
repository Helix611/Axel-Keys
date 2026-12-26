"""bake.py [layer.bin]: build the layer trained on this computer into the next installer.

Takes the trained layer of the installed program (numbers only: no words, corrections or phrases),
measures it on neutral test texts against the layer built in now, and puts it in place only if
nothing gets worse. Build the program afterwards as usual."""
import os, shutil, subprocess, sys
import score

MODEL, BUILT_IN = "train/out/model.bin", "crates/app/assets/layer.bin"
SETS = ["dev-fix-ru", "dev-fix-rureal", "dev-fix-troll", "dev-fix-en", "dev-complete-ru", "dev-complete-en"]


def measure(layer):
    env = {"LAYER": os.path.abspath(layer)} if os.path.getsize(layer) else {}
    out = {}
    for s in SETS:
        its = score.items(s)
        out[s] = score.score(its, score.run(MODEL, its, {**env, **({"TROLL": "1"} if "troll" in s else {})}))
    return out


if __name__ == "__main__":
    new = sys.argv[1] if len(sys.argv) > 1 else "target/layer.bin"
    if len(sys.argv) < 2:
        exe = os.path.expandvars(r"%LOCALAPPDATA%\Programs\AxelKeys\AxelKeys.exe")
        if subprocess.run([exe, "--export-layer", os.path.abspath(new)]).returncode:
            sys.exit("The installed program has no trained layer yet.")
    old, now = measure(BUILT_IN), measure(new)
    good = 0.0
    bad = []
    for s in SETS:
        print(f"{s:18} was {old[s]}\n{'':18} now {now[s]}")
        if "score" in now[s]:
            d = now[s]["score"] - old[s]["score"]
            good += d * 10
            if d < -0.003: bad.append(s)
        else:
            d = now[s]["fixed"] - old[s]["fixed"] - 2 * (now[s]["wrong"] - old[s]["wrong"])
            good += d
            if d < -0.2 or now[s]["spoiled"] > old[s]["spoiled"] + 3: bad.append(s)
    if bad or good <= 0:
        sys.exit(f"Not built in: it does not help other people. Worse: {', '.join(bad) or 'nothing, but no gain either'}")
    shutil.copy(new, BUILT_IN)
    print("Built in. Now build the installer.")
