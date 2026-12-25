--@ family: inventory and shop
--@ about: A text that has to be one of a few fixed words is no longer the player's own text. Found in Imperium.
--@@ ServerScriptService.Build (Script)
local remotes = game.ReplicatedStorage.BuildRemotes
local function show(words)
	workspace.Sign.Gui.Label.Text = words
end
remotes.One.OnServerEvent:Connect(function(player, kind)
	if kind ~= "House" and kind ~= "Hotel" then
		return
	end
	show(kind) --! unfiltered-text: fine | House or Hotel
end)
remotes.Two.OnServerEvent:Connect(function(player, place, kind)
	if typeof(place) ~= "string" or (kind ~= "House" and kind ~= "Hotel") then
		return
	end
	show(kind) --! unfiltered-text: fine | House or Hotel
	show(place) --! unfiltered-text: confirmed | any text
end)
remotes.Three.OnServerEvent:Connect(function(player, kind)
	assert(player.Character)
	if player.Team == nil or kind ~= "Red" then return end
	show(kind) --! unfiltered-text: fine | only Red
end)
remotes.Four.OnServerEvent:Connect(function(player, kind)
	if kind ~= "House" or player.Name ~= "Builder" then
		print("no house")
	end
	show(kind) --! unfiltered-text: confirmed | it goes on after the message
end)
remotes.Five.OnServerEvent:Connect(function(player, kind, other)
	if kind ~= "House" and other ~= "Hotel" then
		return
	end
	show(kind) --! unfiltered-text: confirmed | any text, if the other one is Hotel
end)
remotes.Six.OnServerEvent:Connect(function(player, kind)
	if kind == "House" or kind == "Hotel" then
		return
	end
	show(kind) --! unfiltered-text: confirmed | anything but these two
end)
remotes.Seven.OnServerEvent:Connect(function(player, kind)
	if player.Team == nil and (kind ~= "House" and kind ~= "Hotel") then
		return
	end
	show(kind) --! unfiltered-text: confirmed | anybody in a team can say anything
end)
remotes.Eight.OnServerEvent:Connect(function(player, kind)
	task.spawn(function()
		if kind ~= "House" then
			return
		end
		print("a house")
	end)
	show(kind) --! unfiltered-text: confirmed | only the inner function ends
end)
remotes.Nine.OnServerEvent:Connect(function(player, kind)
	if player.Team then
		if kind ~= "House" then
			return
		end
	end
	show(kind) --! unfiltered-text: confirmed | without a team, anything
end)
