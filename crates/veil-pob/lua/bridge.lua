-- Loads builds and compares items the way PoB's item tooltip does.

local function fail(message)
	error(message, 0)
end

local function promptText()
	local text = StripEscapes(launch.promptMsg):gsub("\nPress .*", ""):gsub("%s+", " ")
	return (text:gsub("^%s*Error:%s*", ""))
end

if launch.promptMsg then
	fail(promptText())
end
local main = launch.main
local build = main and main.modes and main.modes.BUILD
if not build then
	fail("Path of Building не запустился")
end

local loaded = false
local loadError = "билд не загружен"

local function loadBuild(name, xml)
	if GlobalCache and GlobalCache.cachedData then
		wipeGlobalCache()
	end
	launch.promptMsg = nil
	main.popups = { }
	-- Skips Shutdown of the previous build, which may be half initialised or try to save.
	main.mode = nil
	build.abortSave = nil
	main:SetMode("BUILD", false, name, xml)
	launch:OnFrame()

	if launch.promptMsg then
		return promptText()
	end
	if not build.targetVersion then
		return "билд от другой версии игры: открой и сохрани его в Path of Building"
	end
	if main.newMode or build.abortSave ~= false or not (build.calcsTab and build.calcsTab.mainOutput) then
		return "Path of Building не смог открыть билд"
	end
end

local function load(name, xml)
	loaded = false
	local ok, err = pcall(loadBuild, name, xml)
	if not ok or err then
		loadError = "билд не загружен: " .. tostring(err)
		fail(tostring(err))
	end
	loaded = true
	collectgarbage("collect")
end

local function finite(value)
	if type(value) == "number" and value == value and value > -math.huge and value < math.huge then
		return value
	end
end

local function relative(new, old)
	if old and old > 0 then
		return finite((new or 0) / old * 100 - 100)
	end
end

-- Same filtering as buildMode:CompareStatList.
local function diffStats(stats, seen, statList, actor, base, output, keyPrefix, labelPrefix)
	local skill = actor and actor.mainSkill
	local flags = skill and skill.activeEffect.statSet.skillFlags
	for _, data in ipairs(statList) do
		local stat = data.stat
		if stat and (not data.flag or (flags and flags[data.flag])) and not data.childStat and stat ~= "SkillDPS"
				and not seen[keyPrefix .. stat] then
			local new, old = output[stat] or 0, base[stat] or 0
			if type(new) == "number" and type(old) == "number" then
				local diff = finite(new - old)
				if stat == "FullDPS" and not output[stat] then
					diff = 0
				end
				if diff and (diff > 0.001 or diff < -0.001)
						and (not data.condFunc or data.condFunc(new, output) or data.condFunc(old, base)) then
					local percent
					if data.compPercent and new ~= 0 and old ~= 0 then
						percent = finite(new / old * 100 - 100)
					end
					seen[keyPrefix .. stat] = true
					table.insert(stats, {
						key = keyPrefix .. stat,
						label = labelPrefix .. (data.label or stat),
						diff = diff * ((data.pc or data.mod) and 100 or 1),
						percent = percent,
						lower_is_better = data.lowerIsBetter or false,
						unit_percent = (data.fmt or ""):find("%%%%") ~= nil,
					})
				end
			end
		end
	end
end

local damageLabels = {
	FullDPS = "Full DPS",
	CombinedDPS = "Combined DPS",
	TotalDPS = "Hit DPS",
	AverageDamage = "Average Damage",
	CombinedAvg = "Combined Total Damage",
}

local function damageMetric(base, env, minionSkill)
	if (base.FullDPS or 0) > 0 then
		return "FullDPS", false
	end
	local minion = minionSkill and base.Minion ~= nil
	local source = minion and base.Minion or base
	local skill = (minion and env.minion or env.player).mainSkill
	-- PoB rates skills like Viper Strike per use; their CombinedDPS leaves out ailments.
	local perUse = skill and skill.activeEffect.statSet.skillFlags.showAverage
	for _, stat in ipairs(perUse and { "CombinedAvg", "AverageDamage" } or { "CombinedDPS", "TotalDPS", "AverageDamage" }) do
		if (source[stat] or 0) > 0 then
			return stat, minion
		end
	end
end

local function compareSlot(item, slot, calcFunc, base, level)
	local env = build.calcsTab.mainEnv
	local equipped = build.itemsTab.items[slot.selItemId]
	local output = calcFunc({ repSlotName = slot.slotName, repItem = item })
	local minionSkill = env.player.mainSkill.minion ~= nil

	local stats, seen = { }, { }
	if minionSkill and base.Minion and output.Minion then
		diffStats(stats, seen, build.minionDisplayStats, env.minion, base.Minion, output.Minion, "Minion.", "Minion ")
	end
	diffStats(stats, seen, build.displayStats, env.player, base, output, "", "")

	local result = {
		slot = slot.label or slot.slotName,
		replaced = equipped and equipped.name,
		already_equipped = #stats == 0 and equipped ~= nil
			and equipped.name == item.name and equipped.baseName == item.baseName,
		ehp_percent = relative(output.TotalEHP, base.TotalEHP),
		stats = stats,
		unmet = { },
	}

	local stat, minion = damageMetric(base, env, minionSkill)
	if stat then
		local old = (minion and base.Minion or base)[stat]
		local new = (minion and (output.Minion or { }) or output)[stat] or 0
		result.damage_key = (minion and "Minion." or "") .. stat
		result.damage_percent = relative(new, old)
		local diff = finite(new - old)
		if not seen[result.damage_key] and diff and (diff > 0.001 or diff < -0.001) then
			table.insert(stats, {
				key = result.damage_key,
				label = (minion and "Minion " or "") .. damageLabels[stat],
				diff = diff,
				percent = result.damage_percent,
				lower_is_better = false,
				unit_percent = false,
			})
		end
	end

	for _, attr in ipairs({ "Str", "Dex", "Int", "Omni" }) do
		local required, have = finite(output["Req" .. attr]), finite(output[attr])
		local missingBefore = (finite(base["Req" .. attr]) or 0) - (finite(base[attr]) or 0)
		-- Shortages the build already had are not this item's fault.
		if required and have and required > have and required - have > missingBefore then
			table.insert(result.unmet, { what = attr, required = required, have = have })
		end
	end
	if level and level > build.characterLevel then
		table.insert(result.unmet, { what = "Level", required = level, have = build.characterLevel })
	end
	return result, stat == nil
end

local function compareSlots(item)
	local itemsTab = build.itemsTab
	itemsTab:UpdateSockets()
	local env = build.calcsTab.mainEnv
	local weaponSet = env and env.weaponSet or itemsTab.activeItemSet.weaponSet
	local slots = { }
	for slotName, slot in pairs(itemsTab.slots) do
		if itemsTab:IsItemValidForSlot(item, slotName) and not slot.inactive
				and (not slot.weaponSet or slot.weaponSet == weaponSet) and (slot.weaponSet or slot.shown()) then
			table.insert(slots, slot)
		end
	end
	table.sort(slots, function(a, b) return a.slotName < b.slotName end)
	return slots
end

-- Own item first ("already equipped"), then empty slots, then the biggest gain.
local function rank(result)
	local group = result.already_equipped and 2 or not result.replaced and 1 or 0
	return group, (result.damage_percent or 0) + (result.ehp_percent or 0)
end

local function compare(text)
	if not loaded then
		fail(loadError)
	end
	local item = new("Item"):Item(text)
	local result = {
		item_name = item.name or "?",
		unparsed = { },
		level_required = item.requirements and item.requirements.level,
		character_level = build.characterLevel,
		no_main_skill = false,
		slots = { },
	}
	if not item.base then
		result.unsupported = "unknown_base"
		return result
	end
	item:BuildModList()
	for _, lines in ipairs({ item.enchantModLines, item.runeModLines, item.implicitModLines, item.explicitModLines }) do
		for _, line in ipairs(lines or { }) do
			if line.extra then
				table.insert(result.unparsed, line.line)
			end
		end
	end
	if item.base.flask or item.base.charm then
		result.unsupported = "flask_or_charm"
		return result
	end

	local slots = compareSlots(item)
	if #slots == 0 then
		return result
	end
	local calcFunc, base = build.calcsTab:GetMiscCalculator()
	for _, slot in ipairs(slots) do
		local compared, noDamage = compareSlot(item, slot, calcFunc, base, result.level_required)
		result.no_main_skill = noDamage
		table.insert(result.slots, compared)
	end
	table.sort(result.slots, function(a, b)
		local groupA, scoreA = rank(a)
		local groupB, scoreB = rank(b)
		if groupA ~= groupB then
			return groupA > groupB
		end
		if scoreA ~= scoreB then
			return scoreA > scoreB
		end
		return a.slot < b.slot
	end)
	return result
end

return {
	load = load,
	compare = compare,
	version = tostring(launch.versionNumber),
}
