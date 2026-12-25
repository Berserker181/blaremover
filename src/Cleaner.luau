-- Remembers what has to be undone when the plugin stops, and undoes it in the opposite order.

local Cleaner = {}
Cleaner.__index = Cleaner

export type Cleaner = typeof(setmetatable({} :: { work: { () -> () } }, Cleaner))

function Cleaner.new(): Cleaner
	return setmetatable({ work = {} }, Cleaner)
end

function Cleaner.add(self: Cleaner, work: () -> ())
	table.insert(self.work, work)
end

function Cleaner.connect(self: Cleaner, signal: any, handler: (...any) -> ())
	local connection = signal:Connect(handler)
	self:add(function()
		connection:Disconnect()
	end)
end

function Cleaner.clean(self: Cleaner)
	-- One failure must not keep the rest from being cleaned up.
	while #self.work > 0 do
		pcall(table.remove(self.work) :: () -> ())
	end
end

return Cleaner
