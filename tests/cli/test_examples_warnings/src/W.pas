unit W;

interface

/// ```pascal
/// var X: Integer; // warning: unused-variable
/// ```
///
/// ```pascal compile-fail
/// var X: Integer;
/// Missing(1); var S: string := 1; // error: E0700 //error: E0702
/// ```
///
/// - Indented and hidden:
///
///   ```pascal
///     //# Missing(1);
///   ```
///
/// ```pascal
/// StrToInt('x'); // raises: SysUtils.EConvertError
/// ```
///
/// ```pascal
/// StrToInt('x'); // raises: Other.EConvertError
/// ```
///
/// ```pascal compile-fail
/// ```
procedure P;

implementation

procedure P;
begin
end;

end.
