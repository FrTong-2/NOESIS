(module (func (export "f") (param $x i32) (result i32) (local $s i32)
  block loop
    local.get $x i32.eqz br_if 1
    local.get $s local.get $x i32.add local.set $s
    local.get $x i32.const 1 i32.sub local.set $x br 0
  end end
  local.get $s i32.const 3 i32.add))
