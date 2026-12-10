# About Lumen Faces

A guide for participants, families and organizers. Versión en español: [ACERCA-DE.md](ACERCA-DE.md).

This document explains what Lumen Faces is, what it is for, how it works, and what it does (and does not do) with people's photos and faces. Every statement about the program was checked against its code and configuration. Where something cannot be guaranteed, the text says so.

## Contents

1. [What Lumen Faces is](#1-what-lumen-faces-is)
2. [Who it is for and the typical camp workflow](#2-who-it-is-for-and-the-typical-camp-workflow)
3. [How it works, in plain words](#3-how-it-works-in-plain-words)
4. [Privacy and security](#4-privacy-and-security)
5. [Good practices for organizers](#5-good-practices-for-organizers)
6. [Limitations](#6-limitations)
7. [Legal notices](#7-legal-notices)
8. [FAQ](#8-faq)
9. [Contact and data requests](#9-contact-and-data-requests)

---

## 1. What Lumen Faces is

Lumen Faces is a free, open-source program for Windows 10 and 11 computers. It helps an organization sort the photos of an event by person: the organizer loads a few reference photos of each participant, the program looks for that person in all the event photos, and it prepares one folder, collage or zip file per person to share.

It runs entirely on the organizer's computer: offline by default, with no accounts and no cloud services. The only connection it can make is an optional check for new versions, which only happens if the person agrees (see [4.1](#41-offline-no-accounts-no-telemetry)).

## 2. Who it is for and the typical camp workflow

It is meant for organizers of camps, retreats, youth groups and similar events who take many photos and want to give each family the photos of their child without checking them one by one. No technical knowledge is needed: the home screen has three steps (People, Photos, Results), plus a screen for sharing.

Typical flow:

| Step | What happens | Who |
|---|---|---|
| 1. Consent | Before the event, each participant (or their parent or guardian, for minors) gives written authorization for face recognition. See [section 5](#5-good-practices-for-organizers). | Organization |
| 2. Reference photos | 3 to 5 clear photos of each person are taken, one folder per person, named with a number and the name (for example `001_Ana_Perez`). | Organization |
| 3. Create the project | When creating a project, the program asks the organizer to confirm that everyone agreed to be recognized by their face, not only to be photographed, and that for minors a parent or guardian agreed. | Organizer |
| 4. People | The people folder is chosen. The program reads the reference photos and warns if a photo has no face, several faces, or is not usable. | Organizer |
| 5. Photos | The folders with the event photos are chosen and "Find people in photos" is pressed. It can be paused, or the program closed, and resumed later. | Organizer |
| 6. Review | Faces the program is unsure about are shown one at a time: confirm, pick someone else, say it is nobody on the list, or skip. Undo is available. | Organizer |
| 7. Results | Each person is shown with their photos, and wrong ones can be removed. If an unknown face appears in 3 or more photos, the program groups it as "Person A", "Person B", and so on, and it can be given a name. | Organizer |
| 8. Share | One folder, collage or zip per person is exported (zips can optionally be split into 25 MB files). Each person or family receives only their own. | Organizer |
| 9. Close | After the event, the face data is deleted (see [section 4.5](#45-how-to-delete-the-data)). | Organizer |

Note: a photo that shows several people is exported to the folder of each of them. Sharing one person's folder therefore also shares the other people who appear in those photos.

## 3. How it works, in plain words

1. **Detect.** The program goes through each photo and locates the faces, using a model called YuNet.
2. **Turn a face into a numeric "signature".** For each face, a second model (AuraFace) produces a list of 512 numbers called an *embedding*. It is a mathematical signature of that face's features.
3. **Compare.** The signature of each face in the event photos is compared with the signatures of each person's reference photos. The result is a similarity score between 0 and 1 (cosine similarity). For each person, the best score among all their reference photos is used.
4. **Decide with thresholds.** With the default values:
   - If the best score is 0.45 or higher, beats the next person by at least 0.06, and the face is of sufficient quality: it is assigned automatically.
   - If it is between 0.30 and 0.45, or the gap to another person is small, or the face is small (under about 40 pixels): it goes to **human review**.
   - If it is below 0.30: it stays unknown.
5. **Human review.** A person confirms or corrects the doubtful cases. Only photos assigned automatically or confirmed are exported; doubtful, unknown or rejected ones are not.

These thresholds are starting values, not measured on a large set of photos. The advanced options let you adjust them, and the program suggests adjustments once there are at least 20 review answers.

**An embedding is not a photo.** It is a list of numbers that this program cannot turn back into an image. Even so, it is biometric data: it can be used to recognize a person within the same system, so it is treated with the same care as a photo (see sections 4 and 7).

**The models come pretrained.** Lumen Faces only runs existing models (inference). The program contains no code for training or fine-tuning, and it does not modify the model files. People's photos are not used to train or improve any artificial intelligence.

The models and the engine that runs them:

| Component | Role | License |
|---|---|---|
| YuNet (2023mar) | Face detection | MIT |
| AuraFace-v1 (glintr100), converted to FP16 | Recognition (the numeric signature) | Apache-2.0 |
| ONNX Runtime 1.31 | Runs the models | MIT |
| DirectML 1.15.4 (`DirectML.dll`) | Allows using the graphics card | Microsoft license (proprietary, redistributable) |

If the computer has a compatible graphics card, the program uses it (DirectML); otherwise it uses the processor. There is also an option to choose manually, and a low-power mode ("Keep the computer usable" under Advanced options) that uses half the worker threads so the computer stays usable while processing, at the cost of taking longer.

## 4. Privacy and security

### 4.1 Offline, no accounts, no telemetry

What was verified in the code:

- The window's Content Security Policy (CSP) in `src-tauri/tauri.conf.json` blocks every connection to external sites from the window: it only allows internal communication between the interface and the program. The window permissions (`src-tauri/capabilities/default.json`) include only internal communication, the folder picker and the save dialog; there is no network permission and no free file-system access.
- The only network request the running program can make is the optional update check. The first time the program opens it asks whether it may check for new versions; nothing is requested until the answer is yes, and it can be changed at any time in Settings. The request is made by the program itself (not by the window), is a single read of GitHub's latest-release information (the version number and the release notes), and sends no photos, faces, names, paths or project data. If it fails for any reason (no internet, timeout), nothing is shown. Its code is in `src-tauri/src/service/update.rs`.
- The ONNX Runtime engine is started with telemetry disabled (`with_telemetry(false)`).
- There is no automatic updater: the program never downloads or installs anything by itself. When a newer version exists it only says so, and its button opens the download page in your browser. There are no accounts and no analytics.
- The optional help report (Settings, Help) is saved as a zip file that the person sends on their own; it contains counts, versions and error reasons, and no photos, names, paths or faces.

What the program **cannot guarantee** is the internal behavior of closed-source Microsoft components such as `DirectML.dll` and the Windows WebView2 component. The DirectML license, included in the repository, states in general terms that Microsoft software "may" collect data and refers to Microsoft's documentation. No call in Lumen Faces' code sends data, and there is no evidence that they do so in this use, but they cannot be audited. If you need an extra guarantee, use the program on a computer with no internet connection, or block its network access with Windows Firewall.

A note on installation: the installer includes a small WebView2 bootstrapper, and Windows 11 already ships WebView2. On a computer that lacks it, the bootstrapper may need a connection to install it. That is part of the installer, not of the running program.

### 4.2 What is stored

Everything is stored in the **project folder** (for example `Campamento2026.lumen`), in the place the organizer chooses:

| What | Where | Detail |
|---|---|---|
| People's names | Project database (`project.db`, SQLite) | Text |
| Signatures (embeddings) of the reference photos | `project.db` | One per reference photo, plus a source label (file name) and a hash of the photo. **The reference photo itself is not stored.** |
| Faces found in event photos | `project.db` | Position of the face in the photo, landmarks, numeric signature and quality. |
| List of photos | `project.db` | Path relative to the chosen folder, hash, status. It does not contain the photos. |
| Decisions and review answers | `project.db` | Which person was assigned to which face, with a history for undo. |
| Thumbnails | The project's `cache` folder | Small face crops (160 px) and photo previews (320 px) for the review screens. These **are images of faces**. They can be regenerated. |
| Automatic backups | `backups` folder | Copies of `project.db`, and therefore with the same signatures. |
| Exports | The folder the organizer chooses when sharing | Photos, collages and zips per person. |

Outside the project, the program stores only the recent-projects list (the Windows user's configuration folder, `recent-projects.json`: project name and path) and interface preferences (such as language).

**Original photos are not modified.** The program reads them, does not copy them into the project and does not write to the source folders. When exporting, each person's folder holds either a hardlink to the original file (on the same NTFS disk, which uses no extra space) or a copy when a link is not possible. Collages and zips are new files. Because exports are copies or links of the originals, they keep the photo's metadata (for example the date and, if the camera recorded it, the location).

**Retention:** the data stays until it is deleted. The program does not delete it on its own.

### 4.3 Who can see the data

Anyone with access to the computer (or to the project folder, or to a disk or USB drive where it is copied) while a Windows session is open. The program does not encrypt the project folder. Recommendations:

- Use a Windows account with a password and lock the screen when away.
- Turn on disk encryption (BitLocker, or Windows device encryption, depending on the edition).
- Do not leave copies of the project on USB drives, in email or in personal cloud storage.
- Delete the data when the event is over.

### 4.4 Unknown people and the "Sin identificar" folder

Faces that match nobody on the list and appear in 3 or more different photos are grouped as "Person A", "Person B", and so on. These are people who **did not enroll** and probably have not given authorization: handle them carefully and do not share those folders without checking them.

The remaining unknown faces can be exported to a folder called **"Sin identificar"** (Unidentified). This folder is **optional and off by default**, so that, unless the organizer turns it on deliberately, no folders are created with photos of people nobody identified. It is turned on with the **Include the "Unidentified" folder** checkbox on the share screen.

### 4.5 How to delete the data

| Action | What it removes | What it keeps |
|---|---|---|
| **Settings, Privacy, "Delete the face data…"** | All faces found (with their signatures), the signatures of the reference photos, the decisions, the thumbnails and all earlier backups, and it compacts the database. It is irreversible. An automated test inspects the bytes of the file after the deletion. | The list of photos, people's names and everything exported. After this, the project can no longer recognize anyone. |
| **Remove a person** (on the person's screen) | Their name, their reference photos, the decisions about them and earlier backups (a fresh one is made). | The faces of that person found in the event photos **remain in the project** as unassigned faces; to remove them, use the face data deletion. Anything already exported is not touched either. |
| **Delete the project folder** (in Windows File Explorer) | Everything inside, including the database. The program has no button for this. | The original photos and the exports, which are outside the project. |
| **Delete the exported folders** (File Explorer) | The copies that were delivered or prepared. | — |

To remove every trace: use "Delete the face data", delete the project folder, delete the exported folders no longer needed (and the delivered copies, if applicable), and empty the Recycle Bin. Normal Windows file deletion is not forensic erasure; disk encryption helps in that case.

**Uninstalling** the program (Windows Settings, Apps) removes the program, not the projects or photos, which are in folders chosen by the user. If they are no longer needed, they must be deleted as described above.

## 5. Good practices for organizers

- **Written informed consent.** The form must expressly cover **face recognition** (not only taking and publishing photos): what it is used for, who does it, how long the data is kept, how rights are exercised, and that the authorization is voluntary. For minors, the authorization must come from a parent or guardian.
- **No penalty for declining.** Whoever does not authorize must not be left out of the activity; their photos are simply not enrolled.
- **3 to 5 reference photos per person:** frontal, a slight turn to each side and one smiling; avoid pure profiles; one sharp face per photo, with good light. If the person usually wears a cap or glasses, include one photo like that.
- **Share each folder only with that person or their family.** Remember that other people appear in group photos.
- **Review** the "Person X" and "Sin identificar" folders before sharing anything.
- **Protect the computer** (password, disk encryption) and do not copy the project to unprotected devices.
- **Delete the data when the event ends**, and do not keep it "just in case".
- **Do not use real people's photos as test data** without their authorization.
- **Provide a contact channel** so people can request access, correction or deletion (see [section 9](#9-contact-and-data-requests)).

## 6. Limitations

Face recognition is an estimate, not a certainty.

- **Errors can happen:** mistaking two similar people (for example siblings) or missing a person who does appear.
- The hardest cases are: covered faces (mask, cap, hands), profile views, small or blurry faces in group photos, low light, and changes of appearance compared with the reference photos.
- The initial thresholds have not been calibrated on a large set of real photos. In a small internal test (28 photos, 4 people) no photo was assigned to a wrong person, but some people were not found. That is a small test, not a guarantee.
- That is why **human review** exists: doubtful cases are never assigned automatically, and photos can be removed from a person's folder. Even so, a reviewer can make mistakes, so it is worth glancing at the folders before sharing.
- HEIC and RAW photos and videos are not supported (they are flagged as unsupported).

## 7. Legal notices

> This section is informational and is **not legal advice**. Consult a lawyer experienced in data protection before using the program with real data.

### 7.1 Software without warranty

Lumen Faces is distributed under the **MIT license** (file [`LICENSE`](../LICENSE)) "as is", without warranty of any kind, express or implied, including merchantability, fitness for a particular purpose or absence of errors. The authors are not liable for claims or damages arising from its use.

### 7.2 Data controller

Whoever uses the program (the organization, group or person who loads photos and data of other people) is the **data controller** (in Colombia, *Responsable del Tratamiento*) for that data, not the authors of the program. The authors do not receive, see or have access to the data being processed, because everything happens on the user's computer. The organization is responsible for obtaining authorizations, answering people's requests, protecting the data and deleting it when it is no longer needed.

### 7.3 Colombia

References (only articles that were checked against the texts published in official normograms are cited):

- **Ley Estatutaria 1581 de 2012** (personal data protection):
  - Art. 5: biometric data are considered **sensitive data**.
  - Art. 6: processing sensitive data is prohibited except in certain cases, among them the data subject's **explicit authorization**.
  - Art. 7: processing the personal data of **children and adolescents** is prohibited, except for data of a public nature, subject to the conditions set by regulation and case law (respect for their prevailing rights).
  - Art. 8: rights of data subjects (to know, update and rectify their data, among others, and to file complaints with the SIC).
  - Art. 9: prior and informed authorization of the data subject, obtained in a way that can be consulted later.
  - Art. 17: duties of controllers (for example, keeping the authorization and adopting an internal policy manual).
  - Art. 19: the **Superintendencia de Industria y Comercio (SIC)**, through its Delegation for Personal Data Protection, is the data protection authority.
- **Decreto 1377 de 2013**, compiled into the **Decreto Único Reglamentario 1074 de 2015** (Commerce, Industry and Tourism sector):
  - Art. 12 of Decreto 1377 (compiled as art. 2.2.2.25.2.9 of Decreto 1074): special requirements for processing data of children and adolescents: it must respond to and respect their best interests and ensure respect for their fundamental rights.
  - Art. 6 of Decreto 1377 (compiled as art. 2.2.2.25.2.3): for sensitive data, the data subject must be told they are not obliged to authorize the processing, and their explicit consent is required.

Depending on the case, other obligations may also apply (such as the National Database Registry, the data processing policy and the privacy notice). A lawyer can tell you which ones apply to your organization. The law may change: always check the current text on the SIC website ([sic.gov.co](https://www.sic.gov.co)).

### 7.4 Other jurisdictions

If people located in other countries take part, other laws may apply. For example, in the European Union the General Data Protection Regulation (GDPR) treats biometric data used to identify a person as a special category of data (Art. 9) with stricter rules.

### 7.5 Prohibited uses

Do not use Lumen Faces for surveillance, to track or identify people without their consent, to build profiles, or for any unlawful purpose or one that infringes the rights of third parties.

### 7.6 Third-party licenses

The bundled models and libraries have their own licenses, listed in [`THIRD_PARTY_NOTICES.md`](../THIRD_PARTY_NOTICES.md): YuNet (MIT), AuraFace-v1 (Apache-2.0) and ONNX Runtime (MIT), among others. The only component that is not open source is Microsoft's `DirectML.dll`, redistributed under the *Microsoft Software License Terms*; its text is in [`third_party/DirectML-LICENSE.txt`](../third_party/DirectML-LICENSE.txt) and it allows redistribution inside Windows applications. No InsightFace model is used or shipped.

### 7.7 Notice

This document is not legal advice. Consult a lawyer.

## 8. FAQ

**Do you upload my face to the internet?**
No. The program has no feature that sends photos or data over the internet, and its window blocks external connections. It works offline. The only connection it can make is an optional check for new versions (only if you agree, and you can turn it off in Settings): it reads the latest version number and release notes from GitHub and sends nothing about you or your photos. See [4.1](#41-offline-no-accounts-no-telemetry) for the limits of what can be verified about Microsoft components.

**Do you train an AI with my photos?**
No. The models come already trained and the program only runs them. It has no training code and, besides, the data does not leave the computer.

**Can I be recognized in other photos outside the camp?**
The program only compares faces inside that event's project, with the folders the organizer loads. It has no global database and no internet search. Someone with access to the project, or to their own copies of the photos, could compare them using another program; that is why the organization must protect the project and delete the data.

**Is my face stored as a photo?**
A numeric signature (512 numbers) is stored for each reference photo and each face found. For the review screens, small face crops (160 px) are also stored in the project folder. The crops and signatures are removed with "Delete the face data".

**Are the original photos modified?**
No. The program only reads them. Exports are links or copies; collages and zips are new files.

**How do I ask for my data to be deleted?**
Write to the event's organization (see [section 9](#9-contact-and-data-requests)). The organization can remove the person from the project, delete the face data and delete their exported folders. If you get no answer, in Colombia you can file a complaint with the SIC.

**Who can see my data?**
Anyone with access to the computer or the project folder. The program's authors do not receive it.

**Can the program make mistakes?**
Yes. That is why doubtful cases go through human review and photos can be removed from a person's folder.

**What happens to my data when the event ends?**
It stays until the organization deletes it. Good practice is to delete it when the event ends.

**Can my minor children take part?**
Only with the authorization of a parent or guardian that expressly covers face recognition. Whoever does not authorize must not be left out of the activity.

**If the program is uninstalled, are the projects deleted?**
No. Projects and photos are in folders chosen by the user, outside the install folder, and are not touched on uninstall. They must be deleted separately.

**What if I do not want my child to appear in a folder that was shared?**
Ask the organization to remove them from the project and to withdraw the delivered copies; the organization can also delete the exports it made.

## 9. Contact and data requests

> This section is completed by the organization that uses the program. The authors of Lumen Faces do not receive requests about other organizations' data.

- Data controller: **[organization name]**
- Email for questions and requests (access, correction, deletion, revocation of authorization): **[email]**
- Phone or address (optional): **[detail]**
- Response time: **[time set by the organization, in line with the law]**
- Data processing policy: **[link or location]**

Template line: `[nombre de la organización] — [correo]`

If the answer is not satisfactory, in Colombia a complaint can be filed with the Superintendencia de Industria y Comercio (SIC).
