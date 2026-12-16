WAIT: sleeps until an unmasked interrupt is pending (with interrupts
on, the handler then runs and `wait` returns after it). With no source
able to interrupt (none unmasked with a handler), it never returns: the
CPU sleeps for good (the PC's mock stops the program). Bare metal only.
`wait until` on a `shared` variable already sleeps like this.