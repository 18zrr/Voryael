#include "lauxlib.h"
#include "lua.h"
#include "lualib.h"
#include "script.h"
#include <stdlib.h>

/* Picolibc malloc on a non-extensible, process-private arena. */
void *sbrk(ptrdiff_t n) {
  static _Alignas(16) char arena[384 * 1024];
  static ptrdiff_t used;
  if (n < -used || n > (ptrdiff_t)sizeof(arena) - used)
    return (void *)-1;
  void *p = arena + used;
  used += n;
  return p;
}
static void *resize(void *ctx, void *p, size_t old, size_t size) {
  (void)ctx;
  (void)old;
  if (size)
    return realloc(p, size);
  free(p);
  return NULL;
}
static int read_doc(lua_State *l) {
  char buf[4096];
  long n = vor_read(luaL_checkinteger(l, 1), buf, sizeof(buf),
                    luaL_checkinteger(l, 2));
  if (n < 0)
    return luaL_error(l, "document read denied");
  lua_pushlstring(l, buf, n);
  return 1;
}
static int save_doc(lua_State *l) {
  size_t n;
  const char *buf = luaL_checklstring(l, 2, &n);
  if (vor_save(luaL_checkinteger(l, 1), buf, n) < 0)
    return luaL_error(l, "document save denied");
  return 0;
}
int lua_main(void) {
  long n = read_source();
  if (n < 0)
    return 1;
  lua_State *l = lua_newstate(resize, NULL);
  if (!l)
    return 1;
  luaL_requiref(l, "_G", luaopen_base, 1);
  luaL_requiref(l, "table", luaopen_table, 1);
  luaL_requiref(l, "utf8", luaopen_utf8, 1);
  lua_settop(l, 0);
  lua_register(l, "read_doc", read_doc);
  lua_register(l, "save_doc", save_doc);
  int status = luaL_loadbufferx(l, source, n, "stdin", "t");
  if (!status)
    status = lua_pcall(l, 0, 0, 0);
  if (status) {
    size_t len;
    const char *msg = lua_tolstring(l, -1, &len);
    if (msg)
      app_write(msg, len);
    app_write("\n", 1);
  }
  lua_close(l);
  return status != 0;
}
