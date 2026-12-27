"""Targeted synthetic regressions using the actual foreground adapter, without a display."""
import sys, json
from pathlib import Path
from types import SimpleNamespace
ROOT=Path(__file__).resolve().parent
sys.path.insert(0,str(ROOT))
import bridge

def run():
    bridge.SETTINGS=ROOT/'unused-test-pref'
    cases=json.loads((ROOT/'quality.json').read_text())
    channel=bridge.Channel()
    try:
        channel.ready=channel.receive(6)=='READY'
        assert channel.ready and bridge.config(channel.options)=='@025111011111111101011'
        errors=[]; clean=0
        for label,before,word,wanted in cases:
            edit=channel.ask(before,word)
            assert not channel.pending and channel.ready,label
            text=before+word
            if edit:
                old,replacement,_=edit
                assert text.endswith(old),label
                text=text[:-len(old)]+replacement
            if word==wanted:clean+=1
            if text!=before+wanted:errors.append(label)
        print('correct',len(cases)-len(errors),'/',len(cases),'clean cases',clean,'unresolved',errors)
        channel.rules=SimpleNamespace(feedback=False)
        for _ in range(2):channel.returned('helo','hello')
        assert channel.ask('','helo')[1]=='hello'
        channel.rules.feedback=True
        for _ in range(2):channel.returned('helo','hello')
        assert channel.ask('','helo') is None
        channel.feedback_reset()
        assert channel.ask('','helo')[1]=='hello'
        print('undo feedback and reset OK')
        return errors
    finally:channel.stop()

if __name__=='__main__':
    # What the engine is known to miss. Correction quality is measured by tests/exam.py;
    # here only a new miss counts: it means that the Linux side broke something.
    assert set(run())<={'ru.context.03','ru.context.11','en.context.11','ru.layout_sign.05'}
