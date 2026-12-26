# Person segmentation models

Used by the **Person cutout** operator and built into the program.

| File | Picture size | Bytes | SHA-256 |
|---|---|---:|---|
| `person_wide.onnx` | 256 x 144 | 462338 | `7a0adcfdb1715d3b0ff0f61486d8a181c33f4a208343a5abfccbc6540e872d24` |
| `person_square.onnx` | 256 x 256 | 462352 | `3241ac4ad8aa35bdaf33946776db29f7c283a413aa0b0dacb9483594b4531aad` |

## Source

These are Google's MediaPipe Selfie Segmentation models, by Siargey Pisarchyk, Tingbo Hou and Karthik Raveendran. The files are unmodified copies (only renamed) of the ONNX conversions published by `onnx-community`:

- `person_wide.onnx`: https://huggingface.co/onnx-community/mediapipe_selfie_segmentation_landscape/resolve/main/onnx/model.onnx
- `person_square.onnx`: https://huggingface.co/onnx-community/mediapipe_selfie_segmentation/resolve/main/onnx/model.onnx

Google's originals, whose weights were compared with these files:

- https://storage.googleapis.com/mediapipe-models/image_segmenter/selfie_segmenter_landscape/float16/latest/selfie_segmenter_landscape.tflite (SHA-256 `490e9ea734313e0de10fa0cd9e3c6133e36ea4db2b7a49bde9ef019f72796b8e`)
- https://storage.googleapis.com/mediapipe-models/image_segmenter/selfie_segmenter/float16/latest/selfie_segmenter.tflite (SHA-256 `191ac9529ae506ee0beefa6b2c945a172dab9d07d1e802a290a4e4038226658b`)

## Licence

Apache License 2.0, full text in `LICENSE-APACHE-2.0.txt`. It allows use, including commercial use, and redistribution, also in a public repository, as long as the licence text and the notices travel with the files. That is what this folder is for; keep it together.

- Google's model card says "LICENSED UNDER Apache License, Version 2.0": https://developers.google.com/static/ml-kit/images/vision/selfie-segmentation/selfie-model-card.pdf
- Google's model pages and the ONNX conversions are marked `license: apache-2.0`: https://huggingface.co/litert-community/MediaPipe-ImageSegmenter-Selfie-Landscape and https://huggingface.co/litert-community/MediaPipe-ImageSegmenter-Selfie-Square

## Limits

According to the model card they are meant for people close to the camera (up to about 4 m). They are not for surveillance or for recognising who someone is, and can miss thin parts such as fingers.

## Test picture

`test_person.jpg` is only used by the automated tests. It is a crop of NASA's portrait of astronaut Eileen Collins, taken from the scikit-image sample data (https://raw.githubusercontent.com/scikit-image/scikit-image/v0.22.0/skimage/data/astronaut.png), which describes it as "No known copyright restrictions, released into the public domain." (original: https://flic.kr/p/r9qvLn). NASA does not endorse this program.
