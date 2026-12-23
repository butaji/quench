import {LRUCache} from "lru-cache";
export default () => {
    const c = new LRUCache({max: 200}); let hit = 0, x = 1;
    for (let i = 0; i < 2000; i++) {
        x = (x * 48271) % 2147483647;
        const k = "k" + (x % 400);
        if (c.get(k) !== undefined) hit++; else c.set(k, i);
    }
    return hit * 1000 + c.size;
};
