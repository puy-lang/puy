program Chart;

// Draws a bar chart on a canvas of the page (docs/guide/web.md, Puy.Canvas.Browser). The page gives
// the canvas under the name `chart`, and calls `draw` with the values whenever they or the size of
// the canvas change. DrawChart knows nothing of the browser: the same code draws on any backend of
// Puy.Canvas.
//
// Build it with `puy build --target web chart.pas`, then put chart.html (as index.html) in place of
// the page it wrote.

uses
  Puy.Browser,
  Puy.Canvas,
  Puy.Canvas.Browser,
  System.JSON,
  System.Math,
  System.SysUtils;

type
  TItem = record
    Name: string;
    Value: Double;
  end;

// Fills the area from (0, 0) to (Width, Height)
procedure DrawChart(const Canvas: TCanvas; const Width, Height: Double; const Items: TArray<TItem>);
const
  Margin = 12;
begin
  Canvas.FillColor := $FFFFFFFF;
  Canvas.FillRect(0, 0, Width, Height);
  if Items = nil then
    Exit;

  Canvas.Font := TFont.Create('system-ui, sans-serif', 13);
  var Line := Canvas.MeasureText('0');
  var LineHeight := Line.Ascent + Line.Descent;
  var Top := Margin + LineHeight;
  var Bottom := Height - Margin - LineHeight;

  var Largest := 1.0;
  for var Item in Items do
    Largest := Max(Largest, Item.Value);

  Canvas.TextAlign := TTextAlign.Center;
  var Step := (Width - 2 * Margin) / Length(Items);
  for var I := 0 to High(Items) do
  begin
    var Center := Margin + (I + 0.5) * Step;
    var BarHeight := Max(0, (Bottom - Top) * Items[I].Value / Largest);
    var Bar := TPath2D.Create;
    Bar.RoundRect(Center - Step * 0.35, Bottom - BarHeight, Step * 0.7, BarHeight, 4);
    Canvas.FillPaint := TPaint.Linear(0, Top, 0, Bottom, [0, 1], [$4C8DFFFF, $1D4ED8FF]);
    Canvas.Fill(Bar);
    Canvas.FillColor := $1F2937FF;
    Canvas.FillText(Items[I].Value.ToString, Center, Bottom - BarHeight - Line.Descent - 2);
    Canvas.FillText(Items[I].Name, Center, Bottom + Line.Ascent + 4);
  end;

  Canvas.StrokeColor := $9CA3AFFF;
  Canvas.Line(Margin, Bottom, Width - Margin, Bottom);
end;

// [{ "name": "Mon", "value": 3 }, …]
function ReadItems(const Values: TJSONArray): TArray<TItem>;
begin
  SetLength(Result, Values.Count);
  for var I := 0 to Values.Count - 1 do
  begin
    Result[I].Name := Values[I].GetValue<string>('name');
    Result[I].Value := Values[I].GetValue<Double>('value');
  end;
end;

begin
  WriteLn('waiting for the canvas');
  // The page may give it later than it starts the program
  var Page := TBrowserCanvas.WaitFor('chart');
  TBrowser.Expose(
    'draw',
    function(const Args: TJSONArray): TJSONValue
    begin
      var Items := ReadItems(Args[0] as TJSONArray);
      var Canvas := TCanvas.Create(Page);
      DrawChart(Canvas, Page.Width, Page.Height, Items);
      // A command that failed is an exception here, which the page gets
      Canvas.Flush;
      WriteLn(Length(Items), ' bars on ', Page.Width:0:0, ' by ', Page.Height:0:0);
      Result := nil;
    end
  );
  TBrowser.Run;
end.
