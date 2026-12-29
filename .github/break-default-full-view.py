import subprocess, sys
PATH = "crates/app/src/features/workspace.rs"
old = "        if !self.tabs.is_empty() {\n            return;\n        }"
new = "        return;"
text = open(PATH).read()
if text.count(old) != 1:
    sys.exit(f"{PATH}: no single match")
open(PATH, "w").write(text.replace(old, new))
subprocess.run(["git", "--no-pager", "diff"], check=True)
