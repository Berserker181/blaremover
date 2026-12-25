--@@ found
script:Clone().Parent = workspace.Part
--@@ quiet: another script
script.Helper:Clone().Parent = workspace.Part
--@@ quiet: parallel work
local actor = Instance.new("Actor")
script:Clone().Parent = actor
actor.Parent = workspace
