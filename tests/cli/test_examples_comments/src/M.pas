unit M;

interface

type
  TBox<T> = class
  private
    /// ```pascal
    /// WriteLn('private'); // => private
    /// ```
    FValue: T;
  public
    /// ~~~pascal
    /// //#uses Puy.Testing;
    /// //#
    /// TTestClock.Freeze;
    /// TTestClock.Advance(5000);
    /// WriteLn('later'); // => later
    /// ~~~
    property Value: T read FValue;
  end;

/// ```pascal
/// WriteLn('one'); // => one
/// raise Exception.Create('x'); // raises: System.SysUtils.Exception
/// ```
/// ```pascal
/// WriteLn('one'); // => one
/// raise Exception.Create('x'); // raises: Exception
/// ```
/// ```pascal
/// ```
/// ```pascal
/// procedure P;
/// begin
///   raise EConvertError.Create('x'); // raises: Exception
/// end;
/// P;
/// ```
/// ```pascal
/// var S := '''
///   a
///     b
///   ''';
/// WriteLn(S);
/// // => a
/// // =>   b
/// ```
/// ```pascal compile-fail
/// WriteLn('a;  // error: E0007
/// ```
var A, B: Integer;

/// ```pascal
/// {$IFDEF DEBUG}WriteLn('debug');{$ENDIF} // => debug
/// ```
/// ```pascal compile-fail
/// WriteLn('debug');
/// uses System.Math; // error: E0414
/// ```
/// ```pascal
/// //# {$R-}
/// uses
///   System.Math;
/// WriteLn(Max(1, 2)) // => 2
/// ```
procedure Q;

implementation

procedure Q;
begin
end;

end.
