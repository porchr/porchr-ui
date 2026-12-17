-- 시험 플러그인: 대화 창 꾸미기 고리 네 종류 (porchr.transcript.decorate). 받은 ctx마다 부른 수를 센다 (같은 ctx는 다시 부르지 않는다)
local calls = {}
DECORATE_CALLS = calls
local function count(kind, ctx)
  local k = kind .. ":" .. (ctx.block or ctx.stop_reason or ctx.status or "?")
  calls[k] = (calls[k] or 0) + 1
end

-- 블록 머리표: 도구는 상태 이름, 사용자 글은 », 나머지는 엔진 기본 (nil)
porchr.transcript.decorate("block_marker", function(ctx)
  count("block_marker", ctx)
  if ctx.block == "tool" then
    return { { "[" .. ctx.status .. "] ", "Accent" } }
  elseif ctx.block == "user" then
    return "» "
  end
end)

-- 접힌 줄 글: 접힌 작업 과정 줄, 접힌 생각
porchr.transcript.decorate("fold_summary", function(ctx)
  count("fold_summary", ctx)
  if ctx.block == "work" then
    return "~~ work " .. ctx.count .. " · tools " .. ctx.tools .. " · thoughts " .. ctx.thoughts .. " · messages " .. ctx.messages .. " · others " .. ctx.others .. (ctx.running and " · running" or "") .. " ~~"
  elseif ctx.block == "thought" then
    return "thought " .. ctx.chars
  end
end)

-- 도구 요약 줄 (접힌 도구 블록): 결과 첫 줄, 서브에이전트 수
porchr.transcript.decorate("tool_summary", function(ctx)
  count("tool_summary", ctx)
  local rows = {}
  if ctx.first then
    rows[#rows + 1] = "  => " .. ctx.first
  end
  if ctx.subagent then
    rows[#rows + 1] = { { "  => sub tools=" .. ctx.subagent.tools .. " texts=" .. ctx.subagent.texts, "Dim" } }
  end
  if #rows == 0 then
    return nil
  end
  return rows
end)

-- 턴 끝 줄
porchr.transcript.decorate("turn_end", function(ctx)
  count("turn_end", ctx)
  return { { "== END " .. ctx.stop_reason .. " errors=" .. ctx.errors .. " ==", ctx.hl } }
end)
