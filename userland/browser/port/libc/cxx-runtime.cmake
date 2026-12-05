# Native static C++ runtime for the no-exceptions Servo build.
set(CMAKE_SYSTEM_NAME Generic)
set(CMAKE_SYSTEM_PROCESSOR x86_64)
set(CMAKE_C_COMPILER clang)
set(CMAKE_CXX_COMPILER clang++)
set(CMAKE_C_COMPILER_TARGET x86_64-unknown-none-elf)
set(CMAKE_CXX_COMPILER_TARGET x86_64-unknown-none-elf)
set(CMAKE_TRY_COMPILE_TARGET_TYPE STATIC_LIBRARY)
set(CMAKE_SYSROOT "$ENV{ZENITH_C_SYSROOT}")
set(flags "-mno-red-zone -ftls-model=local-exec -D__zenith__=1 -D_POSIX_MONOTONIC_CLOCK=200809L -D_POSIX_C_SOURCE=200809L")
set(CMAKE_C_FLAGS_INIT "${flags} -isystem \"${CMAKE_SYSROOT}/include\"")
# libc++'s C header wrappers must precede Picolibc in the search order.
set(CMAKE_CXX_FLAGS_INIT "${flags} -D_GNU_SOURCE -idirafter \"${CMAKE_SYSROOT}/include\"")
