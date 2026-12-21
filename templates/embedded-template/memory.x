/* Memory layout of the target MCU. This example: STM32F411 (512 KiB flash, 128 KiB RAM).
   CHANGE THIS for your chip; wrong values produce firmware that crashes at boot. */
MEMORY
{
  FLASH : ORIGIN = 0x08000000, LENGTH = 512K
  RAM   : ORIGIN = 0x20000000, LENGTH = 128K
}
