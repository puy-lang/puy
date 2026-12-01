type
  TJsonNumberSyntax = record
  private type
    TState = (Start, Sign, Zero, Digits, Point, Fraction, Exponent, ExponentSign, ExponentDigits, Invalid);
  private
    FState: TState;
  public
    function Scan(C: Integer): Boolean;
    function Token: TJsonToken;
  end;

function JsonDepthLimit(Limit: Integer): Integer;
function JsonDepthError(Limit: Integer): string;
function JsonEscapeAt(const Text: string; var Index: Integer; EscapeNonAscii: Boolean): string;
