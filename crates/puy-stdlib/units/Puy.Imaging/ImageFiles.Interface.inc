type
  TImageFormat = (Unknown, Png, Jpeg);

  // How to read an image; Default(TImageReadOptions) is what the calls without options use
  TImageReadOptions = record
    Limits: TImageLimits;
    // True leaves the pixels as they are stored; False turns them as the Exif orientation says
    KeepOrientation: Boolean;
  end;

  // What a file tells without its pixels
  TImageInfo = record
    Format: TImageFormat;
    // As stored, before the orientation is applied
    Width, Height: Integer;
    // 1 to 8, as in Exif
    Orientation: Integer;
  end;
