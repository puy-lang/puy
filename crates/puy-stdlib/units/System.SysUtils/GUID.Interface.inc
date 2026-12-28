// The GUID routines (docs/spec/stdlib/System/TGUID.md chapter 3) over TGUID of System.

/// Sets `Guid` to a new random GUID (version 4). The result is always 0. Raises
/// `ENotSupportedException` when the host has no source of random numbers. `TGUID.NewGuid` returns
/// the GUID instead.
function CreateGUID(out Guid: TGUID): Integer;
/// The GUID in braces, with uppercase digits.
function GUIDToString(const Guid: TGUID): string;
/// The GUID written in braces. Raises `EConvertError` for any other text.
function StringToGUID(const S: string): TGUID;
function IsEqualGUID(const Guid1, Guid2: TGUID): Boolean;
