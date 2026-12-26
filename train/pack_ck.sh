# pack_ck.sh <model.pt> <out dir> <dict dir>: weights + dictionaries -> one file
set -e
export CUDA_VISIBLE_DEVICES="" PYTHONUTF8=1
train/venv/Scripts/python train/export.py "$1" "$2/w" >/dev/null
./target/tool/prep pack "$2/w" "$3" train/out/counts.tsv "$2/model.bin" | tail -1
