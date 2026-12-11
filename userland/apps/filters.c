#include "voryael.h"

int echo_main(void) {
  char text[256];
  long n = vor_args(text, sizeof(text), 0);
  return n < 0 || zen_write(text, n) != n || zen_write("\n", 1) != 1;
}

int upper_main(void) {
  char text[1024];
  unsigned long offset = 0;
  for (;;) {
    long n = zen_document_read(text, sizeof(text), offset);
    if (n <= 0)
      return n != 0;
    for (long i = 0; i < n; ++i)
      if (text[i] >= 'a' && text[i] <= 'z')
        text[i] -= 'a' - 'A';
    if (zen_write(text, n) != n)
      return 1;
    offset += n;
  }
}
