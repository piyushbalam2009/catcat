-- All active leases belong to one BFS level. Pending entries retain FIFO order.
local pending, active, sequence, throttle = unpack(KEYS)
local clock = redis.call('TIME')
local now = tonumber(clock[1]) * 1000 + math.floor(tonumber(clock[2]) / 1000)
local leases = redis.call('HGETALL', active)
local level
for i = 1, #leases, 2 do
    local job = leases[i]
    local expires = tonumber(string.match(leases[i+1], '^%d+'))
    if expires <= now then
        redis.call('HDEL', active, job)
        redis.call('LPUSH', pending, job)
    else
        level = string.match(job, '^%d+')
    end
end

local job = redis.call('LINDEX', pending, 0)
if not job and not level then return {'done', ''} end
if not job or (level and string.match(job, '^%d+') ~= level) then
    return {'wait', ''}
end
if not redis.call('SET', throttle, '1', 'PX', 1000, 'NX') then
    return {'wait', ''}
end
local token = (now + 60000) .. ':' .. redis.call('INCR', sequence)
redis.call('HSET', active, job, token)
redis.call('LPOP', pending)
return {job, token}
