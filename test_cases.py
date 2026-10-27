from pathlib import Path
import re
import sys
from textwrap import dedent, indent

from tqdm import tqdm

SAMPLES = Path('samples')
MACRO_FILE = Path('rover_lang/src/test_macro.rs')
CONTENTS_REL_PATH = "../../samples"
INDENT = ' '*4

class Script:
    def __init__(self, path):
        self.path = path
        self.script_name = path.stem
        self.script_upper = self.script_name.upper()

    def render_case(self):
        return dedent(f'''\
            #[test]
            fn {self.script_name}() {{
                $func({self.script_upper}_PATH, {self.script_upper}_CONTENTS);
            }}
            ''')

    def render_const(self, hier):
        return dedent(f'''\
            pub const {self.script_upper}_PATH: &str = "{hier}{self.path}";
            pub const {self.script_upper}_CONTENTS: &str = include_str!("{CONTENTS_REL_PATH}/{hier}{self.path}");
            ''')

class Module:
    def __init__(self, name):
        self.scripts = []
        self.submodules = {}
        self.name = name

    def render_case(self, hier, name=None):
        name = name or self.name
        components = []
        components.append(dedent(f"""\
        mod {name} {{
            use super::$func;
        """))

        components.append(indent(self.render_case_body(hier), INDENT))

        components.append("}")
        return '\n'.join(components)

    def render_case_body(self, hier):
        components = []
        if len(self.scripts) > 0:
            components.append(f'use crate::test_macro::data::{hier}*;')

        components.extend(
            script.render_case()
            for script in self.scripts
        )

        components.extend(
            mod.render_case(f'{hier}{mod_name}::')
            for mod_name, mod in self.submodules.items()
        )

        return "\n".join(components)

    def render_constants(self, hier, name=None):
        name = name or self.name
        components = []
        components.append(f'pub mod {name} {{')
        components.extend(
            indent(script.render_const(hier), INDENT)
            for script in self.scripts
        )

        components.extend(
            indent(mod.render_constants(f'{hier}{mod_name}/'), INDENT)
            for mod_name, mod in self.submodules.items()
        )

        components.append('}')

        return '\n'.join(components)

root_mod = Module("samples")

for dirpath, dirnames, filenames in SAMPLES.walk():
    this_mod = root_mod
    for part in dirpath.parts[1:]:
        this_mod = this_mod.submodules.setdefault(part, Module(part))

    for file in filenames:
        this_mod.scripts.append(Script(Path(file)))

assert len(root_mod.scripts) == 0
components = []
for mod in root_mod.submodules.values():
    components.append(dedent(f'''\
        #[macro_export]
        macro_rules! test_{mod.name} {{
            ($func:ident) => {{
        '''))
    components.append(indent(mod.render_case_body(f'{mod.name}::'), 2*INDENT))
    components.append(dedent('''\
            };
        }
        '''))

components.append(root_mod.render_constants('', 'data'))

with open(MACRO_FILE, 'wt') as handle:
    handle.write('\n'.join(components) + '\n')
