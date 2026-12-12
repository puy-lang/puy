unit Files;

// A unit of the package cannot use an internal unit of the standard library either (E2508),
// also from its implementation section.

interface

function Exists(const Path: string): Boolean;

implementation

uses System.SysUtils.Native;

function Exists(const Path: string): Boolean;
begin
  Result := PathKind(Path, True) <> 0;
end;

end.
