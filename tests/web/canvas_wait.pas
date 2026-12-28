program CanvasWait;

// TBrowserCanvas.WaitFor, and what the page does with the canvases while the program runs
// (docs/spec/web.md 4.14). The lines `[js] …` are what the page did, and `[chart] …` what the canvas
// was told (crates/puy-testsuite/web/run.mjs).

uses
  Puy.Canvas,
  Puy.Canvas.Browser,
  Puy.Tasks,
  System.SysUtils;

procedure Report(const E: Exception);
begin
  WriteLn(E.ClassName, ': ', E.Message);
end;

begin
  // A wait given up leaves nothing behind
  try
    TTask.WithTimeout(
      20,
      procedure
      begin
        TBrowserCanvas.WaitFor('chart');
      end
    );
  except
    on E: Exception do
      WriteLn(E.ClassName);
  end;

  // The other tasks go on
  var Other := TTask.Future(
    procedure
    begin
      WriteLn('waiting');
    end
  );
  var Page := TBrowserCanvas.WaitFor('chart');
  Other.Wait;
  WriteLn('size ', Page.Width, ' ', Page.Height);
  var Canvas := TCanvas.Create(Page);
  Canvas.FillColor := $112233FF;
  Canvas.FillRect(0, 0, 1, 1);
  Canvas.Save;
  // What the page sets below, so that the transform alone does not tell the new size
  Canvas.Scale(3, 3);
  Canvas.FillRect(0, 0, 1, 1);
  try
    TBrowserCanvas.WaitFor('chart');
  except
    on E: Exception do
      Report(E);
  end;
  WriteLn('drawn');

  // The page drew on it: what the program needs is set again, its transform is as it was. The
  // page gave it under another name, which does not make it another canvas
  try
    TBrowserCanvas.WaitFor('drawn on');
  except
    on E: Exception do
      Report(E);
  end;
  Canvas.FillRect(0, 0, 1, 1);
  WriteLn('scale ', Page.PixelScale);
  WriteLn('drawn again');

  // The page gave it another size: the program's Save and transform are gone, and the canvas stays
  // open without its name
  try
    TBrowserCanvas.WaitFor('resized');
  except
    on E: Exception do
      Report(E);
  end;
  WriteLn('size ', Page.Width, ' ', Page.Height, ' ', Page.PixelScale);
  Canvas.FillRect(0, 0, 1, 1);
  Canvas.Restore;
  Canvas.FillRect(0, 0, 1, 1);
  try
    TBrowserCanvas.Open('chart');
  except
    on E: Exception do
      Report(E);
  end;

  // What the program leaves on the new size, the page does not get
  Canvas.Save;
  Canvas.Translate(1, 1);
  Canvas.GlobalAlpha := 0.5;
  Canvas.FillRect(0, 0, 1, 1);
  WriteLn('drawn on the new size');

  // The page gives this one another size after the last command
  var Last := TBrowserCanvas.WaitFor('last');
  Last.Save;
  WriteLn('drawn on the last');
  try
    TBrowserCanvas.WaitFor('end');
  except
    on E: Exception do
      Report(E);
  end;

  // The end of the program does not wait for this one
  TTask.Detached(
    procedure
    begin
      TBrowserCanvas.WaitFor('never');
    end
  );
  TTask.Yield;
  WriteLn('done');
end.
