program IOErrorKinds;

// Each network and pipe error kind has its specified ordinal and can be stored
// and read back through EInOutError.ErrorKind.

uses
  System.SysUtils;

var
  Error: EInOutError;
begin
  Error := EInOutError.Create('I/O failure');
  for var Kind := TIOErrorKind.ekConnectionRefused to TIOErrorKind.ekHostUnreachable do
  begin
    Error.ErrorKind := Kind;
    WriteLn(Ord(Kind), ' ', Error.ErrorKind);
  end;
end.
