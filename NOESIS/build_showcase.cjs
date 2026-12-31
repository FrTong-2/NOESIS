// Optional offline gallery generator. All guest compilation and execution uses the Rust tools.
const fs = require("node:fs");
const path = require("node:path");
const assert = require("node:assert/strict");
const { spawnSync } = require("node:child_process");
process.chdir(__dirname);

function run(tool, ...args) {
  const exe = "target/release/" + tool + (process.platform === "win32" ? ".exe" : "");
  const result = spawnSync(exe, args, {timeout: 15000, windowsHide: true});
  if (result.status !== 0) throw new Error([tool,...args,result.error || result.stderr].join(" "));
  return result;
}

const template = fs.readFileSync("docs/semantics.html.in", "utf8");
for (const dir of ["showcase", "readable"]) {
  const cases = JSON.parse(fs.readFileSync(path.join(dir, "cases.json"), "utf8"));
  const gallery = [];
  const book = ["NOESIS 0.5    Exact integer math", "在 NOESIS 目录的 PowerShell 里运行示例。每条命令都可独立执行。"];
  const report = {};
  for (const [id, [title, summary, inputs, expected]] of Object.entries(cases)) {
    const base = path.join(dir, id);
    const src = base + ".ns", pkg = base + ".nsp", bin = base + ".nsb";
    const raw = fs.readFileSync(src);
    const args = inputs.flatMap(x=>["--input",String(x)]);
    if (dir === "showcase") {
      for (const out of [pkg, bin]) run("nsc", "build", src, "-o", out);
    }
    run("nsc", "check", pkg);
    assert.deepEqual(run("nsc","dump",pkg,"--source").stdout,raw);
    // Archived examples retain their original node IDs and control flow.
    const text = run("nsc","dump",pkg,"--explain").stdout.toString();
    const canonical = run("nsc","dump",bin).stdout.toString();
    assert.equal(text.replace(/  #.*$/gm,""),canonical,src);
    const wanted = Buffer.from(expected.map(x=>x+"\n").join(""));
    for (const file of [src,pkg,bin]) assert.deepEqual(run("nsrun",file,...args).stdout,wanted,file);
    const plain = run("nsrun",src,"--no-opt","--stats",...args);
    assert.deepEqual(plain.stdout,wanted);
    const trace = run("nsrun",pkg,"--trace","--stats",...args);
    assert.deepEqual(trace.stdout,wanted);
    const events = trace.stderr.toString().trim().split(/\r?\n/).map(line=>JSON.parse(line));
    const stats = events.pop();
    const nodes = text.trimEnd().split(/\r?\n/).slice(1).map((row,i)=>{
      const [line,origin] = row.split("  # ");
      assert.equal(Number(line.split(" ")[0]),i);
      return {id:i,text:line,line:parseInt(origin,10),visits:0};
    });
    assert.equal(events.length,stats.steps);
    for (const ev of events) {
      const node = nodes[ev.node];
      assert.equal(node.line,ev.line);
      node.visits++;
    }
    const bytes = fs.statSync(bin).size;
    gallery.push({id,title,summary,source:raw.toString(),output:wanted.toString(),inputs:inputs.map(String),steps:stats.steps,before:JSON.parse(plain.stderr).steps,bytes,nodes});
    report[id]={title,inputs,expected,source_bytes:raw.length,nsb_bytes:bytes,nsp_bytes:fs.statSync(pkg).size,unoptimized_steps:JSON.parse(plain.stderr).steps,...stats};
    book.push("",title,"",raw.toString().trimEnd(),"",summary,[".\\nsrun",src,...args].join(" "),"输出  "+expected.join("  "),"─".repeat(52));
  }
  if (dir === "showcase") {
    fs.writeFileSync(path.join(dir,"programs.txt"),"\ufeff"+book.join("\r\n")+"\r\n");
    fs.writeFileSync(path.join(dir,"report.json"),JSON.stringify(report,null,2)+"\n");
  }
  const payload=JSON.stringify(gallery).replaceAll("<","\\u003c");
  fs.writeFileSync(path.join(dir,"index.html"),template.replace("/*CASES*/",()=>payload));
  console.log(dir, gallery.length, "native source / archive / binary triples, output and trace verified");
}
