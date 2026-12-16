Registers marked `linux` are the ones /dev/klausscpu-mmio allows, so
klausscpu-linux programs may use them; bare-metal programs may use all.
`waitable` ones the driver can wait on in the kernel (`wait change`).