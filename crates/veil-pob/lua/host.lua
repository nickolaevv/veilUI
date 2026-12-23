-- Stand-ins for the SimpleGraphic host API, then boots Path of Building.
-- Runs with the PoB folder as the working directory.

-- The worker only reads: nothing of the player's PoB install may change.
local open = io.open
function io.open(name, mode)
	if mode and mode:find("[wa+]") then
		return nil, "read-only"
	end
	if name == "first.run" then
		return nil, "No such file or directory"
	end
	return open(name, mode)
end
local function refuse() return nil, "read-only" end
os.remove, os.rename, os.execute, os.tmpname = refuse, refuse, refuse, refuse
os.exit = function() end
io.popen, io.tmpfile = refuse, refuse
io.output = function() return io.stderr end

-- stdout carries the protocol.
function print(...)
	local parts = { }
	for i = 1, select("#", ...) do
		parts[i] = tostring((select(i, ...)))
	end
	io.stderr:write(table.concat(parts, "\t"), "\n")
end
io.write = function(...) return io.stderr:write(...) end
io.read = function() return nil end
io.stdout = io.stderr

-- Installed PoB keeps libraries in ./lua, a source checkout in ../runtime/lua.
package.path = "./lua/?.lua;./lua/?/init.lua;../runtime/lua/?.lua;../runtime/lua/?/init.lua;./?.lua"
package.cpath = ""
package.preload["lua-utf8"] = function()
	return setmetatable({ next = function(_, i, d) return i + d end }, { __index = string })
end
package.preload["lcurl.safe"] = function() return nil end

local function noop() end
for name in ([[SetWindowTitle SetClearColor SetDrawLayer GetDrawLayer SetViewport SetBlendMode
	SetDrawColor GetDrawColor SetDPIScaleOverridePercent DrawImage DrawImageQuad DrawString RenderInit
	NewFileSearch GetCloudProvider SetCursorPos ShowCursor IsKeyDown Copy Paste MakeDir RemoveDir
	SetWorkDir LaunchSubScript AbortSubScript IsSubScriptRunning ConPrintf ConPrintTable ConExecute
	ConClear SpawnProcess OpenURL SetProfiling TakeScreenshot Restart Exit SetForeground NewArtHandle]]):gmatch("%S+") do
	_G[name] = noop
end

local callbacks = { }
function SetCallback(name, func) callbacks[name] = func end
function GetCallback(name) return callbacks[name] end
function SetMainObject() end

local image = { }
image.__index = image
function image:Load() self.valid = true end
function image:Unload() self.valid = false end
function image:IsValid() return self.valid end
function image:IsLoading() return false end
function image:SetLoadingPriority() end
function image:LoadArtRectangle() end
function image:LoadArtArcBand() end
function image:ImageSize() return 1, 1 end
function NewImageHandle() return setmetatable({ }, image) end
Texture = { new = noop }

function GetScreenSize() return 1920, 1080 end
function GetScreenScale() return 1 end
function GetDPIScaleOverridePercent() return 1 end
function DrawStringWidth() return 1 end
function DrawStringCursorIndex() return 0 end
function StripEscapes(text) return (text:gsub("%^%d", ""):gsub("%^x%x%x%x%x%x%x", "")) end
function GetAsyncCount() return 0 end
function GetCursorPos() return 0, 0 end
function GetTime() return 0 end
function Deflate() return "" end
function Inflate() return "" end
function GetScriptPath() return "." end
function GetRuntimePath() return "" end
-- A missing folder keeps the player's PoB settings and builds out of the worker.
function GetUserPath() return "./veil-no-user-data" end
function GetWorkDir() return "" end

-- PoB files may start with a BOM or a "#@" line.
function loadfile(name)
	local file, err = io.open(name, "rb")
	if not file then
		return nil, err
	end
	local source = file:read("*a")
	file:close()
	source = source:gsub("^\239\187\191", ""):gsub("^#[^\n]*", "")
	return loadstring(source, "@" .. name)
end

function dofile(name)
	return assert(loadfile(name))()
end

function PCall(func, ...)
	local result = { pcall(func, ...) }
	if result[1] then
		return nil, select(2, unpack(result))
	end
	return tostring(result[2])
end

local function loadModule(name)
	if not name:match("%.lua") then
		name = name .. ".lua"
	end
	local func, err = loadfile(name)
	if not func then
		error("LoadModule " .. name .. ": " .. err)
	end
	return func
end

function LoadModule(name, ...)
	return loadModule(name)(...)
end

function PLoadModule(name, ...)
	return PCall(loadModule(name), ...)
end

arg = { }

dofile("Launch.lua")
launch:OnInit()
launch:OnFrame()
