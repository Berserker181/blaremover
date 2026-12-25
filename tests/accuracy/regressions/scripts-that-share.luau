--@ family: large modular project
--@ about: When two scripts mean the same stored value and when they don't. Written after changes to follow.rs that no test noticed.
--@@ ReplicatedStorage.Shared (ModuleScript)
return { version = 1 }
--@@ ServerStorage.PetData (ModuleScript)
return { pets = {} }
--@@ ServerScriptService.TakesNames (Script)
local Shared = require(game.ReplicatedStorage.Shared)
local PetData = require(game.ServerStorage.PetData)
local quest, guild = {}, {}
game.ReplicatedStorage.Rename.OnServerEvent:Connect(function(player, words)
	quest.title = words --! unfiltered-text: fine | "title" says too little: the sign below is about another one
	guild.motto = words --! unfiltered-text #motto: confirmed
	script.Title.Value = words --! unfiltered-text: fine | many scripts have a value called Title
	script.GuildSlogan.Value = words --! unfiltered-text #slogan: confirmed
	PetData.pets.nickname = words --! unfiltered-text #nickname: confirmed
end)
--@@ ServerScriptService.ShowsNames (Script)
local Shared = require(game.ReplicatedStorage.Shared)
local chapter, team = { title = "One" }, { motto = "Go" }
workspace.Sign.Gui.Label.Text = chapter.title --! unfiltered-text: fine | its own title
workspace.Banner.Gui.Label.Text = team.motto --! unfiltered-text #motto: confirmed
local title = workspace.Book.Title
local slogan = workspace.GuildSlogan
workspace.Book.Gui.Label.Text = title.Value --! unfiltered-text: fine | the title of a book
workspace.Wall.Gui.Label.Text = slogan.Value --! unfiltered-text #slogan: confirmed
--@@ ServerScriptService.ShowsPets (Script)
local PetData = require(game.ServerStorage.PetData)
workspace.Pet.Gui.Label.Text = PetData.pets.nickname --! unfiltered-text #nickname: confirmed
--@@ ServerScriptService.Alone (Script)
local club = { motto = "Win" }
workspace.Club.Gui.Label.Text = club.motto --! unfiltered-text: fine | shares no script with the one that takes names
