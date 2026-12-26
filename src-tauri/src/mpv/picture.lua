-- The controls in a further picture window: a bar at the lower edge that shows
-- while the mouse moves, and the keys of the app's own picture window. It only
-- draws and reports; the app acts for all outputs and tells what holds now.

local utils = require("mp.utils")

-- Laid out like the controls in the app's window: the place in the film in a line
-- of its own, the buttons below.
local HEIGHT = 84
local LINE = 18
local IDLE_S = 2.5
local SKIP_S = 10
local VOLUME_STEP = 5
local SPEEDS = { 0.5, 0.75, 1, 1.25, 1.5, 1.75, 2, 2.5, 3 }

local state = { playing = false, live = false, position = 0, duration = 0, volume = 100, speed = 1, comma = false }
local overlay = mp.create_osd_overlay("ass-events")
local mouse = { x = -1, y = -1 }
local width, height, scale = 0, 0, 1
local shown = false
-- The slider being dragged and where it is; the app's answer does not move it meanwhile.
local held, held_value
local zones = {}
-- Whether the list of speeds is open, and where it lies then.
local choosing, list = false, nil
local loud = 100
local toggle_mute, wake

local function send(...)
    mp.commandv("script-message", "syncroute", ...)
end

local function clamp(value, low, high)
    return math.max(low, math.min(high, value))
end

local function clock(seconds)
    local whole = math.floor(math.max(seconds, 0))
    local h, m, s = math.floor(whole / 3600), math.floor(whole / 60) % 60, whole % 60
    if h > 0 then
        return string.format("%d:%02d:%02d", h, m, s)
    end
    return string.format("%d:%02d", m, s)
end

local function shape(color, path)
    return string.format("{\\an7\\pos(0,0)\\bord0\\shad0\\1c&H%s&\\1a&H00&\\p1}%s{\\p0}", color, path)
end

local function box(x0, y0, x1, y1)
    return string.format("m %d %d l %d %d %d %d %d %d", x0, y0, x1, y0, x1, y1, x0, y1)
end

local function text(x, y, value)
    return string.format("{\\an5\\pos(%d,%d)\\bord0\\shad0\\fs18\\1c&HEEEAE8&}%s", x, y, value)
end

local WHITE = "EEEAE8"

-- Shapes with curves and slants, in eighths of a pixel.
local function fine(x, y, points)
    local parts = {}
    for index, point in ipairs(points) do
        local command = index == 1 and "m" or index == 2 and "l" or ""
        parts[#parts + 1] = string.format("%s %d %d", command, math.floor((x + point[1]) * 8 + 0.5), math.floor((y + point[2]) * 8 + 0.5))
    end
    return string.format("{\\an7\\pos(0,0)\\bord0\\shad0\\1c&H%s&\\1a&H00&\\p4}%s{\\p0}", WHITE, table.concat(parts, " "))
end

-- Part of a ring around (cx, cy), two pixels wide, between two angles in degrees.
local function ring(x, y, cx, cy, radius, from, to)
    local points = {}
    for step = 0, 32 do
        local angle = math.rad(from + (to - from) * step / 32)
        points[#points + 1] = { cx + (radius + 1) * math.cos(angle), cy + (radius + 1) * math.sin(angle) }
    end
    for step = 32, 0, -1 do
        local angle = math.rad(from + (to - from) * step / 32)
        points[#points + 1] = { cx + (radius - 1) * math.cos(angle), cy + (radius - 1) * math.sin(angle) }
    end
    return fine(x, y, points)
end

local function render()
    zones, list = {}, nil
    if not shown or width <= 0 then
        overlay:remove()
        return
    end
    local lines = {}
    local function add(line)
        lines[#lines + 1] = line
    end
    local top = height - HEIGHT
    local middle = top + 56
    add(shape("1D1714", box(0, top, width, height)))

    -- A button without a frame; gives the corner of its picture, 24 pixels wide.
    local function button(x, action)
        zones[#zones + 1] = { x0 = x, x1 = x + 40, y0 = middle - 20, y1 = middle + 20, click = action }
        return x + 8, middle - 12
    end
    local function slider(name, x0, x1, y, share)
        add(shape("5A5450", box(x0, y - 2, x1, y + 2)))
        local at = x0 + (x1 - x0) * clamp(share, 0, 1)
        add(shape("FF8C5B", box(x0, y - 2, at, y + 2)))
        add(ring(at, y, 0, 0, 3.5, 0, 360))
        add(shape(WHITE, box(at - 3, y - 3, at + 3, y + 3)))
        zones[#zones + 1] = { x0 = x0 - 8, x1 = x1 + 8, y0 = y - 12, y1 = y + 12, from = x0, to = x1, slider = name }
    end
    local function skip(x, seconds)
        local px, py = button(x, function() send("skip", tostring(seconds)) end)
        local side = seconds < 0 and 1 or -1
        if side == 1 then
            add(ring(px, py, 12, 12.5, 8, 180, -132.5))
        else
            add(ring(px, py, 12, 12.5, 8, 0, 312.5))
        end
        local function at(value)
            return side == 1 and value or 24 - value
        end
        add(fine(px, py, { { at(5.8), 2.4 }, { at(7.8), 2.4 }, { at(7.8), 5.8 }, { at(11.2), 5.8 }, { at(11.2), 7.8 }, { at(5.8), 7.8 } }))
        add(string.format("{\\an5\\pos(%d,%d)\\bord0\\shad0\\fs10\\b1\\1c&H%s&}10", px + 12, py + 13, WHITE))
    end

    local left, right = 14, width - 14
    local position = held == "position" and held_value or state.position
    if not state.live and state.duration > 0 then
        slider("position", left, right, top + LINE, position / state.duration)
    end

    local px, py = button(left, function() send("toggle") end)
    if state.playing then
        add(shape(WHITE, box(px + 6, py + 5, px + 10, py + 19) .. " " .. box(px + 14, py + 5, px + 18, py + 19)))
    else
        add(fine(px, py, { { 8.5, 5 }, { 19.5, 12 }, { 8.5, 19 } }))
    end
    left = left + 44
    skip(left, -SKIP_S)
    left = left + 44
    skip(left, SKIP_S)
    left = left + 44
    if state.next then
        px, py = button(left, function() send("next") end)
        add(fine(px, py, { { 5, 5 }, { 16, 12 }, { 5, 19 } }))
        add(shape(WHITE, box(px + 16, py + 5, px + 19, py + 19)))
        left = left + 44
    end
    px, py = button(left, function() toggle_mute() end)
    add(fine(px, py, { { 4, 9.5 }, { 4, 14.5 }, { 7.5, 14.5 }, { 12, 19 }, { 12, 5 }, { 7.5, 9.5 } }))
    if state.volume > 0 then
        add(ring(px, py, 12.34, 12, 4.5, -45, 45))
        add(ring(px, py, 12.39, 12, 8, -45, 45))
    else
        add(fine(px, py, { { 14.8, 10.2 }, { 16.2, 8.8 }, { 21.2, 13.8 }, { 19.8, 15.2 } }))
        add(fine(px, py, { { 19.8, 8.8 }, { 21.2, 10.2 }, { 16.2, 15.2 }, { 14.8, 13.8 } }))
    end
    left = left + 44
    if width >= 640 then
        slider("volume", left + 6, left + 96, middle, (held == "volume" and held_value or state.volume) / 100)
        left = left + 106
    end
    local time = state.live and "Live" or clock(position) .. " / " .. clock(state.duration)
    add(string.format("{\\an4\\pos(%d,%d)\\bord0\\shad0\\fs18\\1c&H%s&}%s", left + 8, middle, WHITE, time))
    left = left + 8 + #time * 9

    px, py = button(right - 40, function() mp.commandv("cycle", "fullscreen") end)
    for _, corner in ipairs({ { -1, -1 }, { 1, -1 }, { -1, 1 }, { 1, 1 } }) do
        local x, y = px + 12 + corner[1] * 9, py + 12 + corner[2] * 9
        add(shape(WHITE, box(math.min(x, x - corner[1] * 6), math.min(y, y - corner[2] * 2), math.max(x, x - corner[1] * 6), math.max(y, y - corner[2] * 2))))
        add(shape(WHITE, box(math.min(x, x - corner[1] * 2), math.min(y, y - corner[2] * 6), math.max(x, x - corner[1] * 2), math.max(y, y - corner[2] * 6))))
    end
    right = right - 44
    if right - left > 48 then
        local function label(speed)
            local written = tostring(speed) .. "×"
            return state.comma and written:gsub("%.", ",") or written
        end
        button(right - 40, function() choosing = not state.live end)
        add(text(right - 20, middle, label(state.speed)))
        if choosing then
            -- Above the bar, as high as there is room.
            local row = math.min(28, (top - 8) / #SPEEDS)
            list = { x0 = right - 60, x1 = right + 20, y0 = top - row * #SPEEDS, y1 = top }
            add(shape("1D1714", box(list.x0, list.y0, list.x1, list.y1)))
            for index, speed in ipairs(SPEEDS) do
                local y = list.y0 + (index - 1) * row
                local zone = { x0 = list.x0, x1 = list.x1, y0 = y, y1 = y + row }
                local over = mouse.x >= zone.x0 and mouse.x <= zone.x1 and mouse.y >= y and mouse.y < y + row
                if speed == state.speed then
                    add(shape("FF8C5B", box(zone.x0, y, zone.x1, y + row)))
                elseif over then
                    add(shape("3A322D", box(zone.x0, y, zone.x1, y + row)))
                end
                add(text(right - 20, y + row / 2, label(speed)))
                zone.click = function() send("speed", tostring(speed)) end
                -- Before the buttons of the bar.
                table.insert(zones, 1, zone)
            end
        end
    end

    overlay.res_x, overlay.res_y = width, height
    overlay.data = table.concat(lines, "\n")
    overlay:update()
end

-- Silent, or back to the volume before.
function toggle_mute()
    if state.volume > 0 then
        loud = state.volume
    end
    state.volume = state.volume > 0 and 0 or loud
    send("volume", tostring(state.volume))
    wake()
end

local hide = mp.add_timeout(IDLE_S, function()
    if held == nil then
        shown, choosing = false, false
        render()
    end
end)

function wake()
    hide:kill()
    hide:resume()
    shown = true
    render()
end

local function over_bar()
    local over_list = list and mouse.x >= list.x0 and mouse.x <= list.x1 and mouse.y >= list.y0
    return shown and (mouse.y >= height - HEIGHT or over_list)
end

local function drag(zone)
    local share = clamp((mouse.x - zone.from) / (zone.to - zone.from), 0, 1)
    held_value = share * (held == "volume" and 100 or state.duration)
end

local function zone_of(name)
    for _, zone in ipairs(zones) do
        if zone.slider == name then
            return zone
        end
    end
end

mp.observe_property("osd-dimensions", "native", function(_, dimensions)
    if dimensions == nil then
        return
    end
    scale = mp.get_property_number("display-hidpi-scale", 1)
    if scale <= 0 then
        scale = 1
    end
    width, height = dimensions.w / scale, dimensions.h / scale
    render()
end)

mp.observe_property("mouse-pos", "native", function(_, position)
    -- The first report comes without the mouse having moved.
    if position == nil or not position.hover then
        return
    end
    mouse.x, mouse.y = position.x / scale, position.y / scale
    local zone = held and zone_of(held)
    if zone then
        drag(zone)
    end
    wake()
end)

mp.add_forced_key_binding("MBTN_LEFT", "press", function(event)
    if event.event == "down" then
        -- Any press closes the list; the one on its button does not open it again.
        local was_open = choosing
        if not over_bar() then
            choosing = false
            return wake()
        end
        for _, zone in ipairs(zones) do
            if mouse.x >= zone.x0 and mouse.x <= zone.x1 and mouse.y >= zone.y0 and mouse.y <= zone.y1 then
                if zone.slider then
                    held = zone.slider
                    drag(zone)
                else
                    zone.click()
                end
                break
            end
        end
        if was_open then
            choosing = false
        end
        wake()
    elseif event.event == "up" and held then
        send(held == "volume" and "volume" or "seek", tostring(held_value))
        -- Until the app answers, it stays where it was let go.
        state[held] = held_value
        held = nil
        wake()
    end
end, { complex = true })

mp.add_forced_key_binding("MBTN_LEFT_DBL", "double", function()
    if not over_bar() then
        mp.commandv("cycle", "fullscreen")
    end
end)

local function key(name, action, repeats)
    mp.add_forced_key_binding(name, "key-" .. name, action, { repeatable = repeats })
end
key("SPACE", function() send("toggle") end)
key("n", function() send("next") end)
key("m", function() toggle_mute() end)
key("LEFT", function() send("skip", tostring(-SKIP_S)) end, true)
key("RIGHT", function() send("skip", tostring(SKIP_S)) end, true)
local function louder(step)
    state.volume = clamp(state.volume + step, 0, 100)
    send("volume", tostring(state.volume))
    wake()
end
key("UP", function() louder(VOLUME_STEP) end, true)
key("DOWN", function() louder(-VOLUME_STEP) end, true)

mp.register_script_message("syncroute-state", function(json)
    local next_state = utils.parse_json(json)
    if type(next_state) == "table" then
        state = next_state
        if shown then
            render()
        end
    end
end)
