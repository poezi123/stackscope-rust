#!/usr/bin/env python3
"""Run on Linux with Cargo and GCC. Clang, G++, and Rust examples are optional extras."""
from pathlib import Path
import json, shutil, subprocess, tempfile

root = Path(__file__).resolve().parents[1]
engine = root / 'engine/target/release/stackscope-engine'
def run(*args):
    return subprocess.check_output([str(x) for x in args], text=True)
def analyze(binary, source, name):
    catalog = json.loads(run(engine, 'catalog', binary, source))['functions']
    entries = [f for f in catalog if f['name'] == name]
    assert len(entries) == 1, (name, entries)
    assert entries[0]['matches'], (name, 'source lines not mapped')
    return json.loads(run(engine, 'frame', binary, entries[0]['id']))
def variable(frame, name):
    return next(v for v in frame['variables'] if v['name'] == name)
subprocess.check_call(['cargo', 'test', '--manifest-path', str(root/'engine/Cargo.toml'), '--locked', '--offline'])
subprocess.check_call(['cargo', 'build', '--manifest-path', str(root/'engine/Cargo.toml'), '--release', '--locked', '--offline'])
with tempfile.TemporaryDirectory() as d:
    for cc in ['gcc', 'clang']:
        if not shutil.which(cc):
            continue
        binary = Path(d)/cc
        source = root/'examples/demo.c'
        subprocess.check_call([cc,'-g','-O0','-fno-omit-frame-pointer','-fstack-protector-strong',str(source),'-o',str(binary)])
        frame = analyze(binary,source,'demo')
        buf = variable(frame,'buffer')
        assert buf['size'] == 40 and buf['rbp'] is not None, buf
        assert variable(frame,'counter')['size'] == 4
        assert frame['cfaRule'] == {'base':'rbp','offset':16}, frame['cfaRule']
        assert any(s['name']=='Return address (CFI)' and s['rbp']==8 for s in frame['saved'])
        # Cross-check GCC's or Clang's raw DWARF location, not a hardcoded buffer offset.
        expr = buf['location'].split('DW_OP_fbreg: ')[1].split(')')[0]
        expected = int(expr) + (16 if frame['frameBase']['base']=='cfa' else 0)
        assert buf['rbp'] == expected, (buf, expected)
        print(f'{cc}: array size, location, CFI and source mapping OK')
    if shutil.which('gcc'):
        source = root/'examples/struct_demo.c'
        binary = Path(d)/'struct_demo'
        subprocess.check_call(['gcc','-g','-O0','-fno-omit-frame-pointer',str(source),'-o',str(binary)])
        sample = variable(analyze(binary,source,'struct_demo'),'sample')
        assert sample['size']==40, sample
        assert {m['name']:m['memberOffset'] for m in sample['members']} == {'text':0,'count':24,'stamp':32}
        print('gcc: struct members OK')
    if shutil.which('g++'):
        source = root/'examples/demo.cpp'
        binary = Path(d)/'cpp_demo'
        subprocess.check_call(['g++','-g','-O0','-fno-omit-frame-pointer',str(source),'-o',str(binary)])
        sample = variable(analyze(binary,source,'inspect_sample'),'sample')
        assert sample['size']==40, sample
        print('g++: C++ struct size OK')
    if shutil.which('rustc'):
        source = root/'examples/demo.rs'
        binary = Path(d)/'rust_demo'
        subprocess.check_call(['rustc','-C','debuginfo=2','-C','opt-level=0','-C','force-frame-pointers=yes',str(source),'-o',str(binary)])
        frame = analyze(binary,source,'inspect_sample')
        sample = variable(frame,'sample')
        assert sample['size']==40, sample
        print('rustc: Rust struct size OK')
