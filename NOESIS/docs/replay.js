/* Pure projection of a recorded NVM run. No DOM or VM dependencies. */
function playhead(record, requested) {
  const index = Math.max(1, Math.min(requested, record.trail.length))
  return {index, id:record.trail[index-1], first:index===1, last:index===record.trail.length}
}
function displayRows(record) {
  const rows = record.source.trim().split(/\r?\n/)
  const identify = line => line.match(/^(\d+) /)?.[1]
  if (record.builds) {
    const known = new Set(rows.map(identify))
    rows.push("# 运行时新增")
    for (const s of record.final.trim().split("\n")) {
      const id = identify(s)
      if (id !== undefined && !known.has(id)) rows.push(s)
    }
  }
  return rows.map(text => ({text, id:identify(text)}))
}
function replayCommand(name, record) {
  return ".\\nsrun examples\\"+name+".nsb"+
    record.inputs.map(x=>" --input "+x).join("")+
    (record.allow_build?" --allow-build":"")+" --stats"
}
if (typeof module !== "undefined") module.exports = {playhead, displayRows, replayCommand}
