"""Synthetic Git history tests. Creates disposable local repos only."""
from contextlib import redirect_stdout, redirect_stderr
from io import StringIO
from pathlib import Path
import tempfile
import unittest
from release_notes import changed, collect, git, increment, main, out, plan


class ReleaseNotes(unittest.TestCase):
    def setUp(self):
        self.temp=tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.repo=Path(self.temp.name)
        for args in [("init","-q","--initial-branch=main"),("config","user.name","Fixture"),("config","user.email","fixture@example.invalid")]:
            git(self.repo,*args)
        self.base=self.add({"src/edit.rs":"fn main() {\n    let value = 1;\n}\n"},"Initial product")

    def add(self, files, message):
        for name, text in files.items():
            p=self.repo/name
            p.parent.mkdir(parents=True,exist_ok=True)
            p.write_text(text,encoding="utf-8")
        git(self.repo,"add","--all")
        git(self.repo,"commit","-qm",message)
        return out(self.repo,"rev-parse","HEAD")

    def test_version_carry_and_collision(self):
        self.assertEqual(increment((0,2,9)),(0,3,0))
        self.assertEqual(increment((0,9,9)),(1,0,0))
        git(self.repo,"tag","v0.9.9")
        target=self.add({"src/view.rs":"pub struct View;\n"},"Add view")
        self.assertEqual(plan(self.repo,"HEAD",None,None,None,"v"),(target,self.base,"v1.0.0",False))
        git(self.repo,"tag","v1.0.0")
        self.assertEqual(plan(self.repo,"HEAD",None,None,None,"v"),(target,self.base,"v1.0.0",True))
        with self.assertRaises(ValueError):
            plan(self.repo,"HEAD",None,"1.0.1",None,"v")
        with self.assertRaises(ValueError):
            plan(self.repo,"HEAD",None,"0.9.9",None,"v")

    def test_initial_and_untagged_baseline(self):
        self.assertEqual(plan(self.repo,"HEAD",None,None,None,"v"),(self.base,None,"v0.0.1",False))
        self.assertEqual(len(collect(self.repo,self.base,None,{})[0]),1)
        target=self.add({"src/next.rs":"pub struct Panel;\n"},"Panel")
        self.assertEqual(plan(self.repo,"HEAD",self.base,None,"0.2.9","v"),(target,self.base,"v0.3.0",False))

    def test_mixed_formatting_and_maintenance(self):
        docs=self.add({"README.md":"guide\n"},"docs: improve instructions")
        ci=self.add({".github/workflows/test.yml":"name: CI\n"},"ci: tests")
        notice=self.add({"scripts/dependency-notices/crate-LICENSE-MIT":"fixture\n"},"Retain dependency notices")
        test=self.add({"crates/core/tests/context.rs":"// fixture\n"},"test: cover cursor")
        src_test=self.add({"src/tests.rs":"#[test]\nfn shortcut_fixture() {}\n"},"Exercise a host-specific shortcut during testing")
        migration=self.add({"docs/SECURITY.md":"instructions for an existing behavior\n"},"Document existing security migration")
        license_header=self.add({"src/header.rs":"fn unchanged() {}\n"},"Add product fixture")
        license_only=self.add({"src/header.rs":"// SPDX-License-Identifier: MIT\nfn unchanged() {}\n","docs/checks.md":"notes\n"},"Document automatic checks and add license attribution")
        fmt=self.add({"src/edit.rs":"fn main() {\n  let value = 1;\n}\n"},"format source")
        mix=self.add({"src/edit.rs":"fn main() {\n    let value = 2;\n}\n"},"format and set default editor mode")
        security=self.add({"docs/SECURITY.md":"security\n"},"Security compatibility note\n\nRelease-note-en: Review plug-in permissions after upgrades.\nRelease-note-zh-CN: 升级后请重新检查插件权限。")
        candidates,review=collect(self.repo,security,self.base,{})
        self.assertEqual({x[2] for x in candidates},{mix,security,license_header})
        self.assertTrue(any(r[0]==migration and "disclosure" in r[1] for r in review))
        self.assertTrue(any(r[0]==license_only and "Maintenance only" in r[1] for r in review))
        self.assertTrue(any(r[0]==fmt and "mechanical" in r[1] for r in review))
        self.assertTrue({docs,ci,test,src_test,notice}.issubset({r[0] for r in review}))
        self.assertTrue(any(r[0]==mix and "Mixed" in r[1] for r in review))

    def test_exact_revert_and_repeatable_output(self):
        old=self.add({"src/edit.rs":"fn main() {\n    let value = 3;\n}\n"},"Add transient shortcut")
        git(self.repo,"revert","--no-edit",old)
        end=self.add({"src/shortcut.rs":"pub struct Shortcut;\n"},"feat: add shortcuts\n\nRelease-note-en: Assign custom shortcuts.\nRelease-note-zh-CN: 可自定义快捷键。")
        candidates,review=collect(self.repo,end,self.base,{})
        self.assertEqual(candidates,[("Assign custom shortcuts.","可自定义快捷键。",end)])
        self.assertTrue(any(r[1]=="Reverted pair" for r in review))
        outdir=self.repo/"draft"
        args=["--repo",str(self.repo),"--from",self.base,"--target",end,"--version","0.2.0","--output",str(outdir)]
        with redirect_stdout(StringIO()),redirect_stderr(StringIO()):
            self.assertEqual(main(args),0)
            self.assertEqual(main(args),2) # never overwrite previous work
            new=self.repo/"second"
            self.assertEqual(main(args[:-1]+[str(new)]),0)
        self.assertEqual((outdir/"CHANGELOG.zh-CN.md").read_bytes(),(new/"CHANGELOG.zh-CN.md").read_bytes())
        self.assertIn("可自定义快捷键",(outdir/"CHANGELOG.zh-CN.md").read_text())


if __name__=="__main__":
    unittest.main()
