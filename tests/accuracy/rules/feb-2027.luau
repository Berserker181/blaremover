--@@ found
print(workspace.Rig.Torso.Neck:IsA("Motor6D"))
--@@ quiet: both joints
local neck = workspace.Rig.Torso.Neck
print(neck:IsA("Motor6D") or neck:IsA("AnimationConstraint"))
