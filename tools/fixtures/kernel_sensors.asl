// Synthetic ACPI sensor and error cases, compiled on the test host only.
DefinitionBlock ("", "SSDT", 2, "VORYAE", "SENSORS", 1)
{
    Scope (\_SB)
    {
        Device (ECT0)
        {
            Name (_HID, EisaId ("PNP0C09"))
            Name (_UID, 7)
            Name (_GPE, 0x0C)
            Name (_CRS, ResourceTemplate ()
            {
                IO (Decode16, 0x62, 0x62, 1, 1)
                IO (Decode16, 0x66, 0x66, 1, 1)
            })
            OperationRegion (EREG, EmbeddedControl, 0x32, 2)
            Field (EREG, ByteAcc, NoLock, Preserve) { TEMP, 8, TSEC, 8 }
        }
        Device (BATA)
        {
            Name (_HID, EisaId ("PNP0C0A"))
            Name (_UID, 0)
            Name (_STA, 0x1F)
            Name (_BIF, Package (13)
            {
                0, 50000, 40000, 1, 12000, 5000, 2000, 1, 1,
                "TEST", "PRIVATE-SERIAL", "LION", "TEST"
            })
            Method (_BST) { Return (Package (4) { 1, 9000, 10000, 11400 }) }
        }
        Device (BATB)
        {
            Name (_HID, "PNP0C0A")
            Name (_UID, 1)
            Method (_STA) { Return (0x1F) }
            Name (_BIX, Package (21)
            {
                1, 1, 8000, 7200, 1, 11100, 1000, 300, 137, 98000,
                100, 10, 200, 15, 1, 1, "TEST", "PRIVATE-SERIAL", "LION", "TEST", 1
            })
            Name (_BST, Package (4) { 2, 0xFFFFFFFF, 5400, 12100 })
        }
        Device (BATC)
        {
            Name (_HID, "PNP0C0A")
            Name (_UID, 2)
            Name (_STA, 0x0F)
            Name (_BST, Package (4) { 1, 8000, 1800, 11100 })
        }
        Device (ACV0)
        {
            Name (_HID, "ACPI0003")
            Method (_PSR) { Return (One) }
        }
    }
    Scope (\_TZ)
    {
        ThermalZone (TZVA)
        {
            Name (_TMP, 3147)
            Name (_CRT, 3732)
        }
        ThermalZone (TZVB)
        {
            Method (_TMP)
            {
                Return (Add (Multiply (\_SB.ECT0.TEMP, 10), 2732))
            }
            Name (_CRT, 3632)
        }
        ThermalZone (TZVC)
        {
            Method (_TMP)
            {
                Store (0x5C, \_SB.ECT0.TSEC)
                Return (3132)
            }
            Name (_CRT, 3682)
        }
    }
}
