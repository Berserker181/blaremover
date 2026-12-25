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
