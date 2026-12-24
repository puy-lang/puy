unit Demo.Abi;

// The declarations of example.c

interface

uses
  System.SysUtils;

type
  TNotify = reference to function(X: Integer): Integer;
  TPoint = record X, Y: Double; end;
  EDemoError = class(Exception);
  TCounter = class sealed(TRefObject)
  public
    constructor Create(Start: Integer); native;
    procedure Connect(const Handler: TNotify); native;
    function Next: Integer; native;
  end;
function Utf8Length(const S: string): Int64; native;
function Repeated(B: Byte; Count: Integer): TArray<Byte>; native;
function Mirror(const Points: TArray<TPoint>): TArray<TPoint>; native;
function CountDown(Steps: Integer): string; native;
function Home: string; native;

implementation

end.
