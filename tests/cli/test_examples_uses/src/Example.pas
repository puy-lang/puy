unit Example;

interface

const
  /// The example names the units it uses without needing to, and this unit has the name of the
  /// program an example is.
  ///
  /// ```pascal
  /// // A comment before
  /// uses System.Math, System.SysUtils, Example;
  /// WriteLn(Max(Limit, 2)); // => 10
  /// ```
  Limit = 10;

/// The examples of overloads are numbered together.
///
/// ```pascal
/// WriteLn(Twice(1)); // => 2
/// ```
///
/// ```pascal ignore
/// Twice(...)
/// ```
function Twice(Value: Integer): Integer; overload;

/// ```pascal
/// uses Other;
/// WriteLn(Twice(Name)); // => otherother
/// ```
function Twice(const Value: string): string; overload;

/// A whole program names its units.
///
/// ```pascal
/// program Shown;
///
/// uses
///   Example;
///
/// begin
///   WriteLn(Limit); // => 10
/// end.
/// ```
///
/// A unit cannot run.
///
/// ```pascal compile-fail
/// unit Shown; // error: E0408
/// interface
/// implementation
/// end.
/// ```
///
/// ```pascal
/// uses Puy.Testing;
/// Skip('not here');
/// ```
procedure Whole;

implementation

function Twice(Value: Integer): Integer;
begin
  Result := Value * 2;
end;

function Twice(const Value: string): string;
begin
  Result := Value + Value;
end;

procedure Whole;
begin
end;

end.
