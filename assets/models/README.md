# Built-in models

Small neural networks that are built into the program and run on this computer.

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

# Hand models

Used by the **Hand tracking** operator and built into the program. The first finds palms anywhere in a picture, the second finds 21 points on one hand.

| File | Picture size | Bytes | SHA-256 |
|---|---|---:|---|
| `hand_palm.onnx` | 192 x 192 | 3905734 | `78ff51c38496b7fc8b8ebdb6cc8c1abb02fa6c38427c6848254cdaba57fcce7c` |
| `hand_points.onnx` | 224 x 224 | 4099621 | `db0898ae717b76b075d9bf563af315b29562e11f8df5027a1ef07b02bef6d81c` |

## Source

These are Google's MediaPipe palm detection and hand landmark models. The files are unmodified copies (only renamed) of the ONNX conversions in OpenCV Zoo:

- `hand_palm.onnx`: https://media.githubusercontent.com/media/opencv/opencv_zoo/main/models/palm_detection_mediapipe/palm_detection_mediapipe_2023feb.onnx
- `hand_points.onnx`: https://media.githubusercontent.com/media/opencv/opencv_zoo/main/models/handpose_estimation_mediapipe/handpose_estimation_mediapipe_2023feb.onnx

## Licence

Apache License 2.0, full text in `LICENSE-APACHE-2.0.txt`. Both folders of OpenCV Zoo contain that licence, and their READMEs say "All files in this directory are licensed under Apache 2.0 License":

- Google's model card says "LICENSED UNDER Apache License, Version 2.0": https://storage.googleapis.com/mediapipe-assets/Model%20Card%20Hand%20Tracking%20%28Lite_Full%29%20with%20Fairness%20Oct%202021.pdf
- https://github.com/opencv/opencv_zoo/tree/main/models/palm_detection_mediapipe
- https://github.com/opencv/opencv_zoo/tree/main/models/handpose_estimation_mediapipe

## Limits

They are made for hands that are fairly close to the camera. Fast movement, gloves, poor light and hands that cover each other make them less exact. They say where a hand is, not whose hand it is.

## Test picture

`test_hand.jpg` is only used by the automated tests. It is a smaller copy of "A hand" by Khunou S from Wikimedia Commons (https://commons.wikimedia.org/wiki/File:A_hand.jpg), released under CC0 1.0 (public domain dedication).

# Face models

Used by the **Face tracking** operator and built into the program. The first two find faces anywhere in a picture, one those that are near and one those that are far. The third finds 478 points on one face.

| File | Picture size | Bytes | SHA-256 |
|---|---|---:|---|
| `face_near.onnx` | 128 x 128 | 416679 | `0d587885babb52517592ddbe49b700f355f34954c8168eea1b40fba6cf2441c1` |
| `face_far.onnx` | 192 x 192 | 2073075 | `9a13b84d13f060c17e0992630f3f13865eb363ff94cdec65501fce004317899e` |
| `face_points.onnx` | 256 x 256 | 4920979 | `d16e5a55e6a480284d468ee32469692464049518c311662ab3956681de31e3e9` |
| `face_shape.obj` | 468 points of a plain face | 45999 | `8bac80443397e113f41a8b565ea72c59390bc031d9defab289dba7bc0c54e618` |

## Source

These are Google's MediaPipe models BlazeFace short range, BlazeFace full range and Face Mesh V2. Google publishes them only as TensorFlow Lite files. The files here are unmodified copies (only renamed) of ONNX conversions that others made with `tf2onnx`:

- `face_near.onnx`: https://huggingface.co/finisher-editor/finisher-blazeface-short-range-onnx/resolve/main/model.onnx
- `face_far.onnx`: https://huggingface.co/finisher-editor/finisher-blazeface-full-range-onnx/resolve/main/model.onnx
- `face_points.onnx`: https://huggingface.co/fernandotonon/QtMeshEditor-facemesh-onnx/resolve/main/face_landmarks.onnx
- `face_shape.obj`: https://raw.githubusercontent.com/google-ai-edge/mediapipe/v0.10.21/mediapipe/modules/face_geometry/data/canonical_face_model.obj (Google's own file, unmodified)

The conversions store the same numbers with 32 instead of 16 bits. Every weight in the three files was compared with Google's originals, and all are equal:

- https://storage.googleapis.com/mediapipe-models/face_detector/blaze_face_short_range/float16/1/blaze_face_short_range.tflite (SHA-256 `b4578f35940bf5a1a655214a1cce5cab13eba73c1297cd78e1a04c2380b0152f`)
- https://huggingface.co/litert-community/MediaPipe-FaceDetector-BlazeFace-Full-Range/resolve/main/blaze_face_full_range.tflite (SHA-256 `3698b18f063835bc609069ef052228fbe86d9c9a6dc8dcb7c7c2d69aed2b181b`)
- `face_landmarks_detector.tflite` (SHA-256 `c7d54204ce0448474c7f3fa9af494787c0965cbdd6f20fc72867e43046bd43d5`) inside https://storage.googleapis.com/mediapipe-models/face_landmarker/face_landmarker/float16/1/face_landmarker.task (SHA-256 `64184e229b263107bc2b804c6625db1341ff2bb731874b0bcc2fe6544e0bc9ff`)

## Licence

Apache License 2.0, full text in `LICENSE-APACHE-2.0.txt`:

- Google's model cards for all three say "LICENSED UNDER Apache License, Version 2.0": the PDF files in https://huggingface.co/litert-community/MediaPipe-FaceDetector-BlazeFace-Short-Range, https://huggingface.co/litert-community/MediaPipe-FaceDetector-BlazeFace-Full-Range and https://huggingface.co/litert-community/MediaPipe-FaceLandmarker
- The pages of the ONNX conversions are marked `license: apache-2.0`.
- `face_shape.obj` is part of MediaPipe, which is under the same licence: https://github.com/google-ai-edge/mediapipe

## Limits

They are made for faces that look roughly towards the camera, up to a few metres away. Glasses, hands in front of the face, poor light and heads turned far to the side make them less exact. They say where a face is and how it moves. They are not for recognising who someone is, and Google's model cards rule out surveillance.

## Test picture

`test_faces.jpg` is only used by the automated tests. It shows parts of four pictures from Wikimedia Commons side by side, made smaller and without metadata. All are marked as public domain there:

- Abraham Lincoln, photographed by Alexander Gardner in 1863: https://commons.wikimedia.org/wiki/File:Abraham_Lincoln_November_1863.jpg
- Joseph Ducreux, Self-Portrait, Yawning, painted around 1783: https://commons.wikimedia.org/wiki/File:Joseph_Ducreux_-_Self-Portrait,_Yawning_-_71.PA.56_-_J._Paul_Getty_Museum.jpg
- A stone head of King Jayavarman VII in the Musée Guimet, photographed by Vassil from the front and from the side: https://commons.wikimedia.org/wiki/File:Jayavarman_VII_Guimet_90508_1.jpg and https://commons.wikimedia.org/wiki/File:Jayavarman_VII_Guimet_90508_2.jpg
