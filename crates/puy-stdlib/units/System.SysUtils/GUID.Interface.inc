// The GUID routines (docs/spec/stdlib/System/TGUID.md chapter 3) over TGUID of System.

// A new GUID (TGUID.NewGuid: version 4 from the source of random numbers). The result is 0 (no
// error); a missing source raises ENotSupportedException.
function CreateGUID(out Guid: TGUID): Integer;
// The GUID in braces, uppercase (TGUID.ToString).
function GUIDToString(const Guid: TGUID): string;
// The GUID written in braces (TGUID.Create): EConvertError for any other text.
function StringToGUID(const S: string): TGUID;
function IsEqualGUID(const Guid1, Guid2: TGUID): Boolean;
