-- The controls in a further picture window: a bar at the lower edge that shows
-- while the mouse moves, and the keys of the app's own picture window. It only
-- draws and reports; the app acts for all outputs and tells what holds now.

local utils = require("mp.utils")

local HEIGHT = 60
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

local function render()
    zones = {}
    if not shown or width <= 0 then
        overlay:remove()
        return
    end
    local lines = {}
    local function add(line)
        lines[#lines + 1] = line
    end
    local top, middle = height - HEIGHT, height - HEIGHT / 2
    add(shape("1D1714", box(0, top, width, height)))

    local function button(x, w, action)
        add(shape("3A302B", box(x, middle - 19, x + w, middle + 19)))
        zones[#zones + 1] = { x0 = x, x1 = x + w, click = action }
        return x + w / 2
    end
    local function slider(name, x0, x1, share)
        add(shape("50413A", box(x0, middle - 3, x1, middle + 3)))
        local at = x0 + (x1 - x0) * clamp(share, 0, 1)
        add(shape("F0A060", box(x0, middle - 3, at, middle + 3)))
        add(shape("EEEAE8", box(at - 4, middle - 10, at + 4, middle + 10)))
        zones[#zones + 1] = { x0 = x0 - 8, x1 = x1 + 8, from = x0, to = x1, slider = name }
    end

    local left, right = 12, width - 12
    add(text(button(left, 54, function() send("skip", tostring(-SKIP_S)) end), middle, "−10 s"))
    left = left + 60
    local c = button(left, 42, function() send("toggle") end)
    if state.playing then
        add(shape("EEEAE8", box(c - 8, middle - 9, c - 2, middle + 9) .. " " .. box(c + 2, middle - 9, c + 8, middle + 9)))
    else
        add(shape("EEEAE8", string.format("m %d %d l %d %d %d %d", c - 7, middle - 10, c + 10, middle, c - 7, middle + 10)))
    end
    left = left + 48
    add(text(button(left, 54, function() send("skip", tostring(SKIP_S)) end), middle, "+10 s"))
    left = left + 60
    if state.next then
        c = button(left, 42, function() send("next") end)
        add(shape("EEEAE8", string.format("m %d %d l %d %d %d %d", c - 8, middle - 9, c + 5, middle, c - 8, middle + 9) .. " " .. box(c + 5, middle - 9, c + 8, middle + 9)))
        left = left + 48
    end
    left = left + 12

    right = right - 42
    c = button(right, 42, function() mp.commandv("cycle", "fullscreen") end)
    for _, corner in ipairs({ { -1, -1 }, { 1, -1 }, { -1, 1 }, { 1, 1 } }) do
        local x, y = c + corner[1] * 9, middle + corner[2] * 9
        add(shape("EEEAE8", box(math.min(x, x - corner[1] * 6), math.min(y, y - corner[2] * 2), math.max(x, x - corner[1] * 6), math.max(y, y - corner[2] * 2))))
        add(shape("EEEAE8", box(math.min(x, x - corner[1] * 2), math.min(y, y - corner[2] * 6), math.max(x, x - corner[1] * 2), math.max(y, y - corner[2] * 6))))
    end
    if width >= 640 then
        right = right - 20 - 90
        slider("volume", right, right + 90, (held == "volume" and held_value or state.volume) / 100)
        right = right - 20
    end
    if width >= 520 then
        right = right - 58
        local label = tostring(state.speed) .. "×"
        if state.comma then
            label = label:gsub("%.", ",")
        end
        add(text(button(right, 58, function()
            if state.live then
                return
            end
            for _, speed in ipairs(SPEEDS) do
                if speed > state.speed then
                    return send("speed", tostring(speed))
                end
            end
            send("speed", tostring(SPEEDS[1]))
        end), middle, label))
    end
    right = right - 14
    local position = held == "position" and held_value or state.position
    local time = state.live and "Live" or clock(position) .. " / " .. clock(state.duration)
    local room = #time * 9
    add(text(right - room / 2, middle, time))
    right = right - room - 18
    if not state.live and state.duration > 0 and right - left > 40 then
        slider("position", left, right, position / state.duration)
    end

    overlay.res_x, overlay.res_y = width, height
    overlay.data = table.concat(lines, "\n")
    overlay:update()
end

local hide = mp.add_timeout(IDLE_S, function()
    if held == nil then
        shown = false
        render()
    end
end)

local function wake()
    hide:kill()
    hide:resume()
    shown = true
    render()
end

local function over_bar()
    return shown and mouse.y >= height - HEIGHT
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
        if not over_bar() then
            return wake()
        end
        for _, zone in ipairs(zones) do
            if mouse.x >= zone.x0 and mouse.x <= zone.x1 then
                if zone.slider then
                    held = zone.slider
                    drag(zone)
                else
                    zone.click()
                end
                break
            end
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
