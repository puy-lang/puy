unit System;

// The part of System written in Pascal: the members of the standard type helpers besides the
// built-in ToString and Length (docs/spec/objects.md 10.7), and the types every file sees
// (TInstant, TTimeSpan, TGUID, TValue, Nullable<T>) and the memory APIs. TDateTime, TDate and
// TTime are built into the compiler (docs/spec/types.md 8.4), as is the rest of the unit. A
// helper declared here with the name of a built-in helper gives that helper its members; the
// other interface declarations are visible without a `uses`. The compiler reads the files of a
// part only when a file asks for one of its names (docs/spec/stdlib/System/README.md).
//
// The routines of System.SysUtils that are built into the compiler (Trim, AnsiUpperCase, ...)
// are visible here without a `uses`; the Pascal part of System.SysUtils is not.

interface

{$I System/IntegerHelpers.Interface.inc}
{$I System/FloatHelpers.Interface.inc}
{$I System/TBooleanHelper.Interface.inc}
{$I System/TCharHelper.Interface.inc}
{$I System/TStringHelper.Interface.inc}
{$I System/TTimeSpan.Interface.inc}
{$I System/TInstant.Interface.inc}
{$I System/TGUID.Interface.inc}
{$I System/TValue.Interface.inc}
{$I System/Nullable.Interface.inc}
{$I System/MemoryManagerState.Interface.inc}
{$I System/ReportMemoryLeaksOnShutdown.Interface.inc}

implementation

uses
  System.Native;

{$I System/MemoryManagerState.Implementation.inc}
{$I System/IntegerHelpers.Implementation.inc}
{$I System/FloatHelpers.Implementation.inc}
{$I System/TBooleanHelper.Implementation.inc}
{$I System/TCharHelper.Implementation.inc}
{$I System/TStringHelper.Implementation.inc}
{$I System/TTimeSpan.Implementation.inc}
{$I System/TInstant.Implementation.inc}
{$I System/TGUID.Implementation.inc}
{$I System/TValue.Implementation.inc}
{$I System/Nullable.Implementation.inc}

{$I System/ReportMemoryLeaksOnShutdown.Finalization.inc}

end.
