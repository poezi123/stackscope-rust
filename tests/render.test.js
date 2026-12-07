'use strict';
const { test } = require('node:test');
const assert = require('node:assert/strict');
const { render, layout, esc, off } = require('../render');
const fixture = {name:'demo<script>',pc:'0x114d',cfaRule:{base:'rbp',offset:16},frameBase:{base:'cfa',offset:0},cfiRange:['0x114d','0x11e8'],variables:[{name:'buffer',kind:'local',type:'char[40]',size:40,cfa:-64,rbp:-48,rsp:null,status:'stack-relative expression',scope:'function / lexical range',members:[{name:'data',memberOffset:0,size:40,cfa:-64,rbp:-48}]},{name:'counter',kind:'local',type:'int',size:4,cfa:-76,rbp:-60,rsp:null},{name:'optimized',kind:'local',type:'int',size:4,cfa:null,rbp:null,rsp:null,status:'no location in DWARF'}],saved:[{name:'Return address (CFI)',kind:'saved',size:8,cfa:-8,rbp:8},{name:'Saved rbp (CFI)',kind:'saved',size:8,cfa:-16,rbp:0}]};
test('sort order, intervals and gaps',()=>{
 const rows=layout([...fixture.variables,...fixture.saved],'cfa');
 assert.deepEqual(rows.map(r=>r.start),[-8,-16,-64,-76]);
 assert.equal(rows[2].gap,8); assert.equal(rows[3].gap,8); assert.equal(rows[0].end,0);
});
test('overlap, outside scope and zero-sized values',()=>{
 const rows=layout([{name:'a',cfa:-20,size:16},{name:'b',cfa:-10,size:4},{name:'inactive',cfa:0,size:8,scope:'outside lexical range'},{name:'zero',cfa:0,size:0}],'cfa');
 assert.equal(rows.length,2); assert.ok(rows.every(r=>r.overlap));
});
test('safe escaping and offset notation',()=>{
 assert.equal(esc('<script>\"'), '&lt;script&gt;&quot;'); assert.equal(off(-48),'−0x30'); assert.equal(off(8),'+0x8'); assert.equal(off(null),'—');
 const html=render(fixture,{csp:'vscode-webview:',css:'vscode-webview:/stack.css',binary:'/tmp/<x>',label:'static'});
 assert.ok(!html.includes('<script>')); assert.ok(html.includes('demo&lt;script&gt;')); assert.ok(html.includes('−0x30')); assert.ok(html.includes('default-src \'none\'')); assert.ok(html.includes('Expand buffer members')); assert.ok(html.includes('no location in DWARF'));
});
test('unknown basis is not invented',()=>{
 const html=render({name:'x',variables:[{name:'x',size:4,rbp:-4,cfa:null}],saved:[]},{csp:'x',css:'x',binary:'x'});
 assert.ok(html.includes('RBP-relative locations without known CFA conversion')); assert.ok(!html.includes('CFA-relative stack layout'));
});
