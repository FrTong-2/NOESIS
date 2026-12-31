import fs from "node:fs";
import path from "node:path";
import {fileURLToPath} from "node:url";
import {execFileSync} from "node:child_process";
import assert from "node:assert/strict";
import {execute} from "./engine.mjs";

process.chdir(fileURLToPath(new URL("../", import.meta.url)));
const out = "target/site/";
fs.mkdirSync(out, {recursive:true});
const copy = (from, name) => fs.copyFileSync(from, out + name);
for (const name of ["index.html","style.css","app.mjs","engine.mjs","worker.mjs"]) {
  copy("playground/" + name, name);
}
copy("brand/noesis.png","noesis.png");
copy("target/wasm32-unknown-unknown/release/noesis_nvm.wasm","noesis.wasm");
const bytes = fs.readFileSync(out+"noesis.wasm");
const wasm = await WebAssembly.compile(bytes);
assert.deepEqual(WebAssembly.Module.imports(wasm), []);
const examples = {};
const cases = JSON.parse(fs.readFileSync("showcase/cases.json"));
for (const [name,[title,description,inputs,expected]] of Object.entries(cases)) {
  const code = fs.readFileSync("showcase/"+name+".ns","utf8").trimEnd();
  const args = inputs.join(" ");
  examples[name] = {title,description,code,args};
  for (const opt of [true,false]) {
    const run = execute(wasm, code, args, opt);
    assert.equal(run.output,expected.join("\n")+"\n",name);
    if (name==="polynomial") assert.equal(run.steps,opt ? 34 : 13007);
  }
}
assert.equal(execute(wasm,"out input() // -3","7",true).output,"-3\n");
assert.equal(execute(wasm,"out 2**4095","",true).output,(2n**4095n)+"\n");
assert.throws(()=>execute(wasm,"out 2**4096","",true),/4096/);
assert.throws(()=>execute(wasm,"out input()","",true),/input/);
assert.throws(()=>execute(wasm,"out missing","",true),/undefined/);
assert.throws(()=>execute(wasm,"out sum(1..10000000)","",false),/step limit/);
assert.throws(()=>execute(wasm,"out 1 // 0","",true),/zero/);
assert.throws(()=>execute(wasm," ".repeat(131073),"",true),/128/);
const guide = name => [...fs.readFileSync("docs/"+name,"utf8").matchAll(/^```text\r?\n([\s\S]*?)^```/gm)].map(m=>m[1]);
const snippets = guide("LANGUAGE.md");
assert.deepEqual(guide("LANGUAGE.zh-CN.md"),snippets);
const answers = ["55","-3\n0","56\n120\n1\n1","51\n4\n1","55","46\n51"];
assert.equal(snippets.length,answers.length);
snippets.forEach((code,i)=>assert.equal(execute(wasm,code,i===0?"5":"",true).output,answers[i]+"\n"));
fs.writeFileSync(out+"examples.json",JSON.stringify(examples));
const metadata = JSON.parse(execFileSync("cargo",["metadata","--locked","--offline","--format-version","1"]));
const notices = [fs.readFileSync("../LICENSE","utf8")];
for (const pkg of metadata.packages.filter(p=>p.source)) {
  const base = path.dirname(pkg.manifest_path);
  for (const file of fs.readdirSync(base).filter(f=>f.startsWith("LICENSE"))) {
    notices.push(pkg.name+" "+pkg.version+" / "+file+"\n"+fs.readFileSync(path.join(base,file),"utf8"));
  }
}
fs.writeFileSync(out+"licenses.txt",notices.join("\n\n"));
console.log(Object.keys(examples).length+" examples checked both ways. Wasm bytes: "+bytes.length);
