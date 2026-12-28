/// Durations in milliseconds.
///
/// ```pascal
/// WriteLn(Minutes(2)); // => 120000
/// ```
unit Acme.Duration;

interface

uses
  System.SysUtils;

type
  EBadDuration = class(EConvertError)
  end;

  /// Counts up to a limit.
  ///
  /// ```pascal
  /// uses System.Classes;
  ///
  /// //# var Names := TStringList.Create;
  /// //# Names.Add('hidden');
  /// var C := Default(TCounter);
  /// C.Step;
  /// WriteLn(C.Value, ' ', Names[0]); // => 1 hidden
  /// //# Names.Free;
  /// ```
  TCounter = record
    Value: Integer;
    /// Adds one.
    ///
    /// ```pascal
    /// var C := Default(TCounter);
    /// for var I := 1 to 3 do
    /// begin
    ///   C.Step;
    ///   WriteLn('  ', C.Value);
    /// end;
    /// // =>   1
    /// // =>   2
    /// // =>   3
    /// ```
    procedure Step;
  end;

/// The milliseconds of `N` minutes.
///
/// - In a list:
///
///   ```pascal
///   Assert(Minutes(1) = 60000);
///   ```
function Minutes(N: Integer): Integer;

/// Parses a number of minutes such as `5m`.
///
/// # Examples
///
/// ```pascal
/// Assert(ParseDuration('5m') = Minutes(5));
/// ```
///
/// ```pascal
/// try
///   ParseDuration('x');
/// except
///   on E: EBadDuration do
///     WriteLn(E.Message); // => bad duration
/// end;
/// WriteLn('before');      // => before
/// ParseDuration('');      // raises: EConvertError
/// WriteLn('not reached');
/// ```
///
/// It only compiles:
///
/// ```pascal no-run
/// while True do
///   ParseDuration(ParamStr(1));
/// ```
///
/// A fragment:
///
/// ```pascal ignore
/// ParseDuration(...)
/// ```
///
/// ```pascal compile-fail
/// var S: string := ParseDuration('5m'); // error: E0702
/// WriteLn(S);
/// ```
///
/// ```sh
/// echo no
/// ```
function ParseDuration(const S: string): Integer;

implementation

procedure TCounter.Step;
begin
  Inc(Value);
end;

function Minutes(N: Integer): Integer;
begin
  Result := N * 60000;
end;

function ParseDuration(const S: string): Integer;
begin
  if not S.EndsWith('m') then
    raise EBadDuration.Create('bad duration');
  Result := Minutes(StrToInt(S.Substring(0, S.Length - 1)));
end;

end.
