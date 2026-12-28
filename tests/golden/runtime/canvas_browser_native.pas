program CanvasBrowserNative;

// Puy.Canvas.Browser outside the browser (docs/spec/stdlib/Puy.Canvas.Browser/README.md): there is
// no page to give a canvas, and WaitFor does not wait for one.

uses
  Puy.Canvas.Browser,
  System.SysUtils;

begin
  try
    TBrowserCanvas.Open('chart');
  except
    on E: Exception do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
  try
    TBrowserCanvas.WaitFor('chart');
  except
    on E: Exception do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
end.
