/* SDK example: fetch a greeting from a specifically granted HTTP
 * endpoint. The build supplies the destination (QEMU host alias by default). */
#include "voryael.h"
#ifndef APP_IP
#define APP_IP 0x0a000202
#endif
#ifndef APP_PORT
#define APP_PORT 8080
#endif
void _start(void) {
  if (vor_connect(APP_IP, APP_PORT ^ 1) != -13)
    zen_exit(1);
  long fd = vor_connect(APP_IP, APP_PORT);
  if (fd < 0)
    zen_exit(2);
  static const char request[] = "GET / HTTP/1.0\r\n\r\n";
  unsigned long offset = 0;
  while (offset < sizeof(request)-1) {
    long n = vor_send(fd, request+offset, sizeof(request)-1-offset);
    if (n == -11) continue;
    if (n <= 0) zen_exit(3);
    offset += n;
  }
  char text[64];
  for (;;) {
    long n = vor_recv(fd, text, sizeof(text));
    if (n == -11)
      continue;
    if (n < 0 || zen_write(text, n) != n)
      zen_exit(3);
    if (n == 0)
      break;
  }
  zen_exit(vor_close(fd) != 0);
}
