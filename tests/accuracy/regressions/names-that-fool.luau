--@ family: beginner
--@ about: Own functions that have the name of an old Roblox feature, and joints that are handled both ways.
--@@ ServerScriptService.Mail (Script)
local Mail = {}
function Mail:SendAsync(text)
	print("sent", text)
end
Mail:SendAsync("welcome") --! may-2027: fine | an own function
--@@ ServerScriptService.Npc (Script)
local npc = { lines = { "Hi!" } }
function npc:Chat(index)
	print(self.lines[index])
end
npc:Chat(1) --! old-chat-call: fine | an own function
--@@ ReplicatedStorage.Speaker (ModuleScript)
local Speaker = {}
Speaker.__index = Speaker
function Speaker.new()
	return setmetatable({}, Speaker)
end
function Speaker:Chat(words)
	return words
end
return Speaker
--@@ ServerScriptService.UsesSpeaker (Script)
local Speaker = require(game.ReplicatedStorage.Speaker)
local guide = Speaker.new()
guide:Chat("Follow me") --! old-chat-call: fine | an own function
--@@ ServerScriptService.RealChat (Script)
game:GetService("Chat"):Chat(workspace.Npc.Head, "Hello") --! old-chat-call: confirmed
local chat = game:GetService("Chat")
chat:Chat(workspace.Npc.Head, "Hello") --! old-chat-call: confirmed
--@@ StarterGui.RealSend (LocalScript)
local channel = game:GetService("TextChatService").TextChannels.RBXGeneral
channel:SendAsync("hi") --! may-2027: confirmed
--@@ ReplicatedStorage.Joints (ModuleScript)
local Joints = {}
function Joints.isJoint(thing)
	return thing:IsA("Motor6D") or thing:IsA("AnimationConstraint") --! feb-2027: fine | knows the new joints already
end
function Joints.old(thing)
	return thing:IsA("Motor6D") --! feb-2027: unclear | the script knows the new joints, but not here
end
return Joints
--@@ ReplicatedStorage.OnlyOld (ModuleScript)
return function(thing)
	return thing:IsA("Motor6D") --! feb-2027: confirmed
end
