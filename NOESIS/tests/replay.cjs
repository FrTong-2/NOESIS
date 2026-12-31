const assert = require("node:assert/strict")
const {playhead, displayRows, replayCommand} = require("../docs/replay.js")
const records = require("../examples/traces.json")
const report = require("../examples/report.json")
assert.equal(Object.keys(records).length, 20)
let count = 0
for (const [name,record] of Object.entries(records)) {
  const expected = report.cases[name]
  const nodes = new Map(displayRows(record).filter(row=>row.id!==undefined).map(r=>[Number(r.id),r.text]))
  assert.equal(nodes.size,expected.nodes)
  assert.equal(expected.steps,record.trail.length)
  assert.equal(playhead(record,-8).first,true)
  assert.equal(playhead(record,expected.steps+9).last,true)
  for (let i=1; i<=expected.steps;i++){
    const step = playhead(record,i)
    assert.equal(step.id,record.trail[i-1])
    assert.ok(nodes.has(step.id))
    assert.equal(step.last, i===expected.steps)
    assert.equal(step.first,i===1)
    count++
  }
  assert.equal(replayCommand(name,record).includes("--allow-build"),expected.allow_build)
  if (name==="18_builder") assert.deepEqual(record.trail.slice(-3),[100,101,102])
}
console.log(Object.keys(records).length+" programs, "+count+" trace positions verified")
