unit Bad;

interface

/// ```pascal
/// WriteLn(One); // => 1
/// WriteLn('b'); // => c
/// ```
///
/// ```pascal
/// WriteLn(One); // => 1
/// WriteLn('more');
/// ```
///
/// ```pascal
/// WriteLn(One); // => 1
/// // => 2
/// ```
///
/// ```pascal
/// WriteLn('no annotation');
/// Assert(One = 2);
/// ```
function One: Integer;

/// ```pascal
/// Fail(1); // raises: EConvertError
/// ```
///
/// ```pascal
/// Fail(0); // raises: EArgumentException
/// ```
///
/// ```pascal
/// Fail(0);
/// Fail(1); // raises: EArgumentException
/// ```
///
/// ```pascal
/// Fail(1);
/// // raises: EArgumentException
/// ```
///
/// ```pascal
/// Fail(1); // raises: EArgumentException
/// Fail(1); // raises: EArgumentException
/// ```
///
/// ```pascal
/// Fail(1);
/// ```
///
/// ```pascal
/// Halt(0);
/// ```
procedure Fail(N: Integer);

/// ```pascal
/// Undeclared(1);
/// ```
///
/// ```pascal no-run
/// Undeclared(
///   2);
/// ```
///
/// ```pascal compile-fail
/// WriteLn(1);
/// ```
///
/// ```pascal compile-fail
/// WriteLn(1);   // error: E0700
/// Undeclared(1);
/// ```
///
/// ```pascal norun
/// WriteLn(1);
/// ```
///
/// ```pascal
/// var X: Integer; // warning: unused-variable
/// var Y := 1; // warning: unused-function
/// WriteLn(Y);
/// ```
///
/// ```pascal
/// var O := TObject.Create;
/// ```
procedure Compiled;

/// ```pascal
/// Undeclared(1); // error: E0600
/// ```
///
/// ```pascal
/// while True do;
/// ```
procedure Ends;

implementation

uses
  System.SysUtils;

procedure Compiled;
begin
end;

procedure Ends;
begin
end;

function One: Integer;
begin
  Result := 1;
end;

procedure Fail(N: Integer);
begin
  if N = 1 then
    raise EArgumentException.Create('N is 1');
end;

end.
