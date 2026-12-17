-- P5 の比較：構造体の配列の更新（64 個の点を動かし、壁で跳ね返す。structs.pico と同じ計算）
-- 構造体はフィールド名を持つテーブル、配列はテーブルの配列（Lua でふつうに書く形）
local N = 64
local ps = {}

function setup()
  for i = 0, N - 1 do
    ps[i + 1] = { x = (i * 37) % 1000, y = (i * 91) % 1000, vx = i % 7 - 3, vy = i % 5 - 2 }
  end
end

function run(n)
  for _ = 1, n do
    for i = 1, N do
      local p = ps[i]
      p.x = p.x + p.vx
      if p.x < 0 or p.x > 1000 then
        p.vx = -p.vx
      end
      p.y = p.y + p.vy
      if p.y < 0 or p.y > 1000 then
        p.vy = -p.vy
      end
    end
  end
  local sum = 0
  for i = 1, N do
    sum = sum + ps[i].x + ps[i].y
  end
  return sum
end
