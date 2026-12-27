/* modem_loader.c — start modem PIL (no printk) */
extern void *subsystem_get_with_fwname(const char *name, void *dev);

static const char name[] = "modem";

int init_module(void)
{
	subsystem_get_with_fwname(name, 0);
	return 0;
}

void cleanup_module(void)
{
}
