// puy-test: test-fs, clock=100
program ImagingFiles;

// Files of images (docs/spec/stdlib/Puy.Imaging/Files.md): the extension selects the format when
// writing and is not looked at when reading, and a file is only made once there is something to
// write.

uses
  Puy.Imaging,
  Puy.Testing,
  System.IOUtils,
  System.SysUtils;

procedure Check(const Name: string; const Body: TProc);
begin
  try
    Body();
    WriteLn(Name, ': no error');
  except
    on E: Exception do
      WriteLn(Name, ': ', E.ClassName, ': ', E.Message);
  end;
end;

begin
  var Img := TPixelImage.Create(2, 1);
  Img.Colors[1, 0] := TRgbaColor.Create(10, 20, 30, 40);
  Img.SaveToFile('a.png');
  Img.SaveToFile('b.PNG');
  WriteLn(TPixelImage.LoadFromFile('a.png').Colors[1, 0].B);
  WriteLn(TPixelImage.LoadFromFile('b.PNG').Colors[1, 0].A);
  TFile.Move('a.png', 'a.txt');
  WriteLn(TPixelImage.LoadFromFile('a.txt').Width);

  var Options := Default(TImageReadOptions);
  Options.Limits.MaxPixels := 1;
  Check(
    'limit',
    procedure
    begin
      TPixelImage.LoadFromFile('a.txt', Options);
    end
  );
  TFile.WriteAllText('text.png', 'text');
  Check(
    'text',
    procedure
    begin
      TPixelImage.LoadFromFile('text.png');
    end
  );
  Check(
    'missing',
    procedure
    begin
      TPixelImage.LoadFromFile('missing.png');
    end
  );

  Check(
    'no extension',
    procedure
    begin
      Img.SaveToFile('c');
    end
  );
  Check(
    'unknown extension',
    procedure
    begin
      Img.SaveToFile('c.gif');
    end
  );
  Check(
    'empty',
    procedure
    begin
      Default(TPixelImage).SaveToFile('c.png');
    end
  );
  Check(
    'unknown before empty',
    procedure
    begin
      Default(TPixelImage).SaveToFile('c.gif');
    end
  );
  Img.SaveToFile('c.jpg');
  Img.SaveToFile('d.JPEG');
  WriteLn(TPixelImage.ReadInfo(TFile.ReadAllBytes('c.jpg')).Format = TImageFormat.Jpeg);
  WriteLn(TPixelImage.LoadFromFile('d.JPEG').Width);
  Check(
    'too large',
    procedure
    begin
      TPixelImage.Create(65536, 1).SaveToFile('e.jpg');
    end
  );
  WriteLn(
    FileExists('c'),
    ' ',
    FileExists('c.gif'),
    ' ',
    FileExists('c.png'),
    ' ',
    FileExists('e.jpg')
  );

  // The file system a program installs is used
  TFileSystem.Install(TMemoryFileSystem.Create);
  Img.SaveToFile('installed.png');
  WriteLn(TPixelImage.LoadFromFile('installed.png').Width);
  TFileSystem.Uninstall;
  WriteLn(FileExists('installed.png'));
end.
