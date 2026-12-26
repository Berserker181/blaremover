--@@ found
print(workspace.Rig.Torso.Neck:IsA("Motor6D"))
--@@ quiet: both joints
local neck = workspace.Rig.Torso.Neck
print(neck:IsA("Motor6D") or neck:IsA("AnimationConstraint"))
--@@ quiet: a joint that only this game has
local joint = workspace.Rig:FindFirstChild("SwordJoint", true)
if joint and joint:IsA("Motor6D") then
	joint:Destroy()
end
--@@ quiet: a joint that only this game has, by its name
for _, part in workspace.Rig:GetDescendants() do
	if part:IsA("Motor6D") and part.Name == "SwordJoint" then
		part:Destroy()
	end
end
--@@ still: a joint that every avatar has
local joint = workspace.Rig:FindFirstChild("RightWrist", true)
if joint and joint:IsA("Motor6D") then
	joint:Destroy()
end
--@@ still: every joint but one
for _, part in workspace.Rig:GetDescendants() do
	if part:IsA("Motor6D") and part.Name ~= "SwordJoint" then
		part:Destroy()
	end
end
--@@ quiet: joints that only R6 avatars have
local torso = workspace.Rig:WaitForChild("Torso")
local neck = torso:FindFirstChild("Neck")
neck.C0 = CFrame.Angles(0, 0.1, 0)
local turns = { ["Left Hip"] = 1, ["Right Hip"] = 2 }
for _, part in workspace.Rig:GetDescendants() do
	if part:IsA("Motor6D") and turns[part.Name] then
		part:Destroy()
	end
end
--@@ still: one R6 joint, and then every joint of any avatar
local hip = workspace.Shopkeeper.Torso:FindFirstChild("Left Hip")
print(hip)
for _, part in workspace.Rig:GetDescendants() do
	if part:IsA("Motor6D") then
		part:Destroy()
	end
end
--@@ still: joints of both kinds of avatars
local names = { "Left Hip", "LeftHip" }
for _, part in workspace.Rig:GetDescendants() do
	if part:IsA("Motor6D") and table.find(names, part.Name) then
		part:Destroy()
	end
end
--@@ still: asks which kind of avatar it is
local names = if workspace.Rig.Humanoid.RigType == Enum.HumanoidRigType.R15 then {} else { "Left Hip" }
for _, part in workspace.Rig:GetDescendants() do
	if part:IsA("Motor6D") then
		print(names, part)
	end
end
