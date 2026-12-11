#include "port/micropython_embed.h"
#include "py/compile.h"
#include "py/mperrno.h"
#include "py/runtime.h"
#include "py/stackctrl.h"
#include "script.h"

static mp_obj_t read_doc(mp_obj_t handle, mp_obj_t offset) {
  unsigned char buf[4096];
  long n = vor_read(mp_obj_get_int(handle), buf, sizeof(buf),
                    mp_obj_get_int(offset));
  if (n < 0)
    mp_raise_OSError(MP_EACCES);
  return mp_obj_new_bytes(buf, n);
}
static MP_DEFINE_CONST_FUN_OBJ_2(read_doc_obj, read_doc);
static mp_obj_t save_doc(mp_obj_t handle, mp_obj_t data) {
  mp_buffer_info_t buf;
  mp_get_buffer_raise(data, &buf, MP_BUFFER_READ);
  if (vor_save(mp_obj_get_int(handle), buf.buf, buf.len) < 0)
    mp_raise_OSError(MP_EACCES);
  return mp_const_none;
}
static MP_DEFINE_CONST_FUN_OBJ_2(save_doc_obj, save_doc);

void mp_hal_stdout_tx_strn_cooked(const char *s, size_t len) {
  while (len) {
    size_t n = len > 4096 ? 4096 : len;
    if (zen_write(s, n) != (long)n)
      zen_exit(1);
    s += n;
    len -= n;
  }
}
int python_main(void) {
  static _Alignas(16) char heap[256 * 1024];
  int top;
  long n = read_source();
  if (n < 0)
    return 1;
  mp_embed_init(heap, sizeof(heap), &top);
  mp_stack_set_limit(48 * 1024);
  nlr_buf_t catch;
  if (nlr_push(&catch) != 0) {
    mp_obj_print_exception(&mp_plat_print, MP_OBJ_FROM_PTR(catch.ret_val));
    return 1;
  }
  mp_store_global(qstr_from_str("read_doc"), MP_OBJ_FROM_PTR(&read_doc_obj));
  mp_store_global(qstr_from_str("save_doc"), MP_OBJ_FROM_PTR(&save_doc_obj));
  mp_lexer_t *lex =
      mp_lexer_new_from_str_len(MP_QSTR__lt_stdin_gt_, source, n, 0);
  mp_parse_tree_t tree = mp_parse(lex, MP_PARSE_FILE_INPUT);
  mp_call_function_0(mp_compile(&tree, MP_QSTR__lt_stdin_gt_, false));
  nlr_pop();
  mp_embed_deinit();
  return 0;
}
