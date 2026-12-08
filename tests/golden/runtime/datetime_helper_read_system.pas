program DateTimeHelperReadSystem;

// A file that writes a type of System whose declarations write TDateTime (TInstant.ToDateTime)
// reads the part of System.SysUtils with TDateTime's helper, without writing TDateTime itself
// (docs/spec/collections.md 1.2).

uses
  System.SysUtils;

begin
  WriteLn(TInstant.FromUnixSeconds(0).ToDateTime.Year);
  WriteLn(TInstant.FromUnixMillis(1500).ToDateTime.ToString);
end.
