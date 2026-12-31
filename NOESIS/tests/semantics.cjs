// Offline logic check for docs/semantics.html.in. Does not drive a browser or run a guest.
const assert = require("node:assert/strict")
const fs = require("node:fs")
const path = require("node:path")
const {runInNewContext} = require("node:vm")
const root = path.resolve(__dirname, "..")
const template = fs.readFileSync(path.join(root,"docs/semantics.html.in"),"utf8")
const ids = Array.from(template.matchAll(/\bid="([\w-]+)"/g), m => m[1])
const ops = fs.readFileSync(path.join(root,"noesis/isa.tsv"),"utf8")
  .trim().split(/\r?\n/).map(row => row.split(" ")[0])
assert.equal(ids.length,new Set(ids).size)
assert.equal(template.split("/*CASES*/").length,2)
assert.ok(!template.includes("innerHTML"))
const program = template.split("<script>")[1].split("</script>")[0]
const records = [
  {title:"线性函数",summary:"测试中文与换行",source:"\uFEFF# 说明\r\n数值 = input()\r\nout 数值 + 2\r\n",
   output:"5\n",inputs:[3],steps:5,bytes:42,nodes:[
     {id:13,line:2,visits:1,text:"13 input 0 7"},{id:7,line:3,visits:1,text:"7 const 1 2 9"},
     {id:9,line:3,visits:1,text:"9 add 2 0 1 21"},{id:21,line:3,visits:1,text:"21 out 2 23"},
     {id:23,line:3,visits:1,text:"23 halt"}
   ]},
  {title:"<示例>",summary:"字符 < > &",source:"# </script><tag>\nout -98765432109876543210987654321",
   output:"-98765432109876543210987654321\n",inputs:[],steps:3,bytes:54,nodes:[
     {id:0,line:2,visits:1,text:"0 const 201 -98765432109876543210987654321 1"},
     {id:1,line:2,visits:1,text:"1 out 201 2"},{id:2,line:2,visits:1,text:"2 halt"}
   ]}
]
for (const folder of ["readable","showcase"]) {
  const generated = path.join(root,folder,"index.html")
  const html = fs.readFileSync(generated,"utf8").replace(/\r\n/g,"\n")
  const [before,after] = template.replace(/\r\n/g,"\n").split("/*CASES*/")
  assert.ok(html.startsWith(before) && html.trimEnd().endsWith(after.trimEnd()), "regenerate "+folder+"/index.html")
  const json = html.trimEnd().slice(before.length,-after.trimEnd().length)
  assert.ok(!json.includes("<"), "escape < in embedded data")
  const real = JSON.parse(json)
  assert.ok(real.length)
  records.push(...real)
}

// A minimal text-only DOM substitute supplies just what the template reads and writes.
function dom(ids) {
  class Element {
    constructor() { this.children = []; this.attributes = {}; this.text = "" }
    set textContent(value) { this.text = String(value); this.children=[] }
    get textContent() { return this.text + this.children.map(c => c.textContent).join("") }
    setAttribute(attr,value) { this.attributes[attr] = String(value) }
    append(...children) { this.children.push(...children) }
    replaceChildren(...children) { this.children = children }
    getBoundingClientRect() { return {top:0,bottom:12,height:12} }
    scrollIntoView() {}
    select() { this.selected = true }
  }
  const refs = new Map(ids.map(id => [id,new Element()]))
  const document = {createElement:()=>new Element(),getElementById:id=>refs.get(id)}
  const window = {matchMedia:()=>({matches:true})}
  return {document,window}
}

async function verify({$,prompts,describe,cases}) {
  const check = require("node:assert/strict")
  const visible = () => $("nodes").children.filter(button => !button.hidden)
  const on = element => element.attributes["aria-pressed"] === "true"
  check.deepEqual(Object.keys(prompts), ops)
  check.equal($("examples").children.length,cases.length)
  check.equal($("prev").disabled,true)
  check.equal(visible().length,4)
  $("source").children[0].onclick()
  check.equal(visible().length,0)
  check.equal($("none").hidden,false)
  $("all").onclick()
  visible()[2].onclick()
  check.equal($("annotation").textContent,"r2 ← r0 + r1，转到 #21。")
  check.equal(visible().length,5)
  $("only").onclick()
  check.equal(visible().length,4)
  $("next").onclick()
  check.equal($("title").textContent,"<示例>")
  check.ok($("annotation").textContent.includes("-98765432109876543210987654321"))
  check.equal($("source").children[0].children[1].textContent,"# </script><tag>")
  await $("copy").onclick()
  check.equal($("manual").value,cases[1].source)
  check.ok($("manual").selected)
  $("prev").onclick()
  check.ok($("manual").hidden)

  let count = 0
  for (const [caseIndex,example] of cases.entries()) {
    $("examples").selectedIndex = caseIndex
    $("examples").onchange()
    check.equal($("output").textContent, example.output || "（无输出）")
    check.equal($("input").textContent, example.inputs.join("  ") || "无外部输入")
    check.equal($("comparison").hidden, !(example.before > example.steps))
    if (example.before > example.steps) check.ok($("comparison").textContent.includes(String(example.before)))
    check.equal($("next").disabled,caseIndex === cases.length-1)
    for (const [i,button] of $("source").children.entries()) {
      button.onclick()
      check.ok(on(button))
      check.equal(visible().length,example.nodes.filter(node=>node.line===i+1).length)
    }
    $("all").onclick()
    check.equal(visible().length,example.nodes.length)
    for (const [i,button] of visible().entries()) {
      const node = example.nodes[i]
      button.onclick()
      check.ok(on(button) && on($("source").children[node.line-1]))
      check.ok(!$("annotation").textContent.includes("undefined"))
      check.ok(ops.includes(describe(node).op))
      check.equal(button.children[3].textContent,String(node.visits))
      count++
    }
  }
  console.log(cases.length-2,"generated examples + 2 fixtures,",count,"node mappings verified")
}

// Only run the static HTML template's UI script. Even generated cases are supplied as data.
const ui = runInNewContext(
  program.replace("/*CASES*/","records") + "\n({$,prompts,describe,cases})",
  {...dom(ids),records}, {codeGeneration:{strings:false,wasm:false},timeout:5000}
)
verify(ui).catch(error => {console.error(error);process.exitCode=1})
