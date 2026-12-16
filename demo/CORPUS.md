# Demo corpus

**Source:** the 84 public SEC filings cited by FinanceBench's 150 open-source questions (Islam et al. 2023, [github.com/patronus-ai/financebench](https://github.com/patronus-ai/financebench)). Fetch with `demo/fetch_corpus.sh`.

| | |
|---|---|
| Filings | 84 (10-K, 10-Q, 8-K, earnings releases) from 32 companies |
| Pages | **12,013** |
| Pages without a text layer (routed to OCR) | 105 (80 yielded text; the rest are blank or image-only) |
| Gold questions | 150, each with a human-marked answer and evidence page |
| Ingest (text layer, 16 workers) | 6.3 s for all pages |
| OCR of the scanned pages (Docling, CPU) | ~34 min CPU time |
| Statement ledger (rule-based) | 95,152 facts in ~27 s |
| Dense index (BGE-M3 on the RTX 4050) | 10 min 16 s |

| Company | Filing | Pages | Scanned | Source |
|---|---|---|---|---|
| 3M | 10K 2018 | 160 | 0 | [link](https://investors.3m.com/financials/sec-filings/content/0001558370-19-000470/0001558370-19-000470.pdf) |
| 3M | 10K 2022 | 252 | 0 | [link](https://investors.3m.com/financials/sec-filings/content/0000066740-23-000014/0000066740-23-000014.pdf) |
| 3M | 10Q 2023 | 92 | 0 | [link](https://investors.3m.com/financials/sec-filings/content/0000066740-23-000058/0000066740-23-000058.pdf) |
| Activision Blizzard | 10K 2019 | 198 | 0 | [link](https://investor.activision.com/static-files/32abe798-add2-4770-9c7d-4cd3a840ede2) |
| Adobe | 10K 2015 | 116 | 0 | [link](https://www.adobe.com/pdf-page.html?pdfTarget=aHR0cHM6Ly93d3cuYWRvYmUuY29tL2NvbnRlbnQvZGFtL2NjL2VuL2ludmVzdG9yLXJlbGF0aW9ucy9wZGZzL0FEQkUtMTBLLUZZMTUtRklOQUwucGRm) |
| Adobe | 10K 2016 | 112 | 0 | [link](https://www.adobe.com/pdf-page.html?pdfTarget=aHR0cHM6Ly93d3cuYWRvYmUuY29tL2NvbnRlbnQvZGFtL2NjL2VuL2ludmVzdG9yLXJlbGF0aW9ucy9wZGZzL0FEQkUtMTBLLUZZMTYtRklOQUwucGRm) |
| Adobe | 10K 2017 | 107 | 0 | [link](https://www.adobe.com/pdf-page.html?pdfTarget=aHR0cHM6Ly93d3cuYWRvYmUuY29tL2NvbnRlbnQvZGFtL2NjL2VuL2ludmVzdG9yLXJlbGF0aW9ucy9wZGZzL0FEQkUtMTBLLUZZMTctRklOQUwucGRm) |
| Adobe | 10K 2022 | 99 | 0 | [link](https://www.adobe.com/pdf-page.html?pdfTarget=aHR0cHM6Ly93d3cuYWRvYmUuY29tL2NvbnRlbnQvZGFtL2NjL2VuL2ludmVzdG9yLXJlbGF0aW9ucy9wZGZzL0FEQkUtMTBLLUZZMjItRklOQUwucGRm) |
| AES Corporation | 10K 2022 | 257 | 2 | [link](https://d18rn0p25nwr6d.cloudfront.net/CIK-0000874761/3be55db1-bf7e-407a-8062-6a6b8d9dd2f5.pdf) |
| Amazon | 10K 2017 | 85 | 0 | [link](https://d18rn0p25nwr6d.cloudfront.net/CIK-0001018724/02da2a86-7bb9-4bcb-95ae-4ce27ea5e3bc.pdf) |
| Amazon | 10K 2019 | 83 | 0 | [link](https://d18rn0p25nwr6d.cloudfront.net/CIK-0001018724/4d39f579-19d8-4119-b087-ee618abf82d6.pdf) |
| Amcor | 10K 2020 | 195 | 10 | [link](https://portalvhds1fxb0jchzgjph.blob.core.windows.net/press-releases-attachments/1517907/Annual%20report%20%5BSection%2013%20and%2015(d)%2C%20not%20S-K%20Item%20405%5D.pdf) |
| Amcor | 8K 2022 | 9 | 0 | [link](https://portalvhds1fxb0jchzgjph.blob.core.windows.net/press-releases-attachments/1517333/Current%20report.pdf) |
| Amcor | 10K 2023 | 156 | 0 | [link](https://portalvhds1fxb0jchzgjph.blob.core.windows.net/press-releases-attachments/1556025/Annual%20report%20%5BSection%2013%20and%2015(d)%2C%20not%20S-K%20Item%20405%5D.pdf) |
| Amcor | 10Q 2023 | 57 | 0 | [link](https://portalvhds1fxb0jchzgjph.blob.core.windows.net/press-releases-attachments/1516809/Quarterly%20report%20%5BSections%2013%20or%2015(d)%5D.pdf) |
| Amcor | EARNINGS 2023 | 14 | 0 | [link](https://assets.ctfassets.net/f7tuyt85vtoa/lkZ2DcdUS4nrhXzLdqCIw/4de2a47a58532c829039cfa972c7ad78/Amcor_FY23_-_Press_Release_FINAL.pdf) |
| AMD | 10K 2015 | 215 | 2 | [link](https://ir.amd.com/sec-filings/filter/annual-filings/content/0000002488-16-000111/0000002488-16-000111.pdf) |
| AMD | 10K 2022 | 121 | 0 | [link](https://ir.amd.com/sec-filings/content/0000002488-23-000047/0000002488-23-000047.pdf) |
| American Express | 10K 2022 | 260 | 1 | [link](https://s26.q4cdn.com/747928648/files/doc_financials/2022/q4/AMEX-10K-4Q22.pdf) |
| American Water Works | 10K 2020 | 152 | 0 | [link](https://d18rn0p25nwr6d.cloudfront.net/CIK-0001410636/088387fd-7250-4370-80a7-dc5a30ea84ed.pdf) |
| American Water Works | 10K 2021 | 181 | 4 | [link](https://d18rn0p25nwr6d.cloudfront.net/CIK-0001410636/1228947b-ee48-4079-984b-7741727bbcea.pdf) |
| American Water Works | 10K 2022 | 306 | 0 | [link](https://d18rn0p25nwr6d.cloudfront.net/CIK-0001410636/ba508f4d-f3f5-4b6a-beba-e7bef231f5db.pdf) |
| Best Buy | 10K 2017 | 109 | 2 | [link](https://d18rn0p25nwr6d.cloudfront.net/CIK-0000764478/47c2227c-aa33-4fe8-b14c-5f77bc63857e.pdf) |
| Best Buy | 10K 2019 | 107 | 2 | [link](https://d18rn0p25nwr6d.cloudfront.net/CIK-0000764478/17bef9d1-6ef1-4a53-beb8-9c12b07a4a0e.pdf) |
| Best Buy | 10K 2023 | 75 | 0 | [link](https://d18rn0p25nwr6d.cloudfront.net/CIK-0000764478/a7d1c855-4d22-48e4-9d17-b5f5af923dbe.pdf) |
| Best Buy | 10Q 2024 | 30 | 0 | [link](https://d18rn0p25nwr6d.cloudfront.net/CIK-0000764478/5e179976-086d-4c3c-af0c-85fda4b35b9d.pdf) |
| Block | 10K 2016 | 121 | 2 | [link](https://d18rn0p25nwr6d.cloudfront.net/CIK-0001512673/1862b88f-4e6b-4251-be45-4833fc0a0126.pdf) |
| Block | 10K 2020 | 158 | 3 | [link](https://d18rn0p25nwr6d.cloudfront.net/CIK-0001512673/c7b05bfa-5bb8-43b7-9580-9de362ef1e83.pdf) |
| Boeing | 10K 2018 | 136 | 0 | [link](https://d18rn0p25nwr6d.cloudfront.net/CIK-0000012927/fdc164e4-475f-416e-ac75-acd03df4d646.pdf) |
| Boeing | 10K 2022 | 190 | 2 | [link](https://d18rn0p25nwr6d.cloudfront.net/CIK-0000012927/c93682a4-8b3c-4251-a2ed-97c4e474a214.pdf) |
| Coca-Cola | 10K 2017 | 197 | 0 | [link](https://investors.coca-colacompany.com/filings-reports/annual-filings-10-k/content/0000021344-18-000008/0000021344-18-000008.pdf) |
| Coca-Cola | 10K 2021 | 183 | 0 | [link](https://investors.coca-colacompany.com/filings-reports/annual-filings-10-k/content/0000021344-22-000009/0000021344-22-000009.pdf) |
| Coca-Cola | 10K 2022 | 183 | 0 | [link](https://investors.coca-colacompany.com/filings-reports/all-sec-filings/content/0000021344-23-000011/0000021344-23-000011.pdf) |
| Corning | 10K 2020 | 138 | 0 | [link](https://d18rn0p25nwr6d.cloudfront.net/CIK-0000024741/7cdeac7f-277e-4258-ad8e-4ba0f655f368.pdf) |
| Corning | 10K 2021 | 125 | 0 | [link](https://d18rn0p25nwr6d.cloudfront.net/CIK-0000024741/f9519502-38b3-4e0b-94fa-b6a7138812a4.pdf) |
| Corning | 10K 2022 | 159 | 1 | [link](https://d18rn0p25nwr6d.cloudfront.net/CIK-0000024741/eb24002c-e050-45eb-806a-15264d59131c.pdf) |
| Costco | 10K 2021 | 76 | 0 | [link](https://d18rn0p25nwr6d.cloudfront.net/CIK-0000909832/534964a5-44c9-47b3-b3c0-7620830fad6c.pdf) |
| CVS Health | 10K 2018 | 392 | 2 | [link](https://d18rn0p25nwr6d.cloudfront.net/CIK-0000064803/317e65d9-41c0-4975-b3e1-30f7f2616049.pdf) |
| CVS Health | 10K 2022 | 213 | 1 | [link](https://d18rn0p25nwr6d.cloudfront.net/CIK-0000064803/e4b97418-e95e-4391-b2d9-8c604c4950ac.pdf) |
| Foot Locker | 8K 2022 | 4 | 0 | [link](https://investors.footlocker-inc.com/static-files/1ad2000b-8d76-4acd-8048-90b6fc17fee1) |
| Foot Locker | 8K 2022 | 31 | 0 | [link](https://investors.footlocker-inc.com/static-files/6120b3ac-d921-4d93-9e7a-c2685e4b74b0) |
| General Mills | 10K 2019 | 140 | 0 | [link](https://d18rn0p25nwr6d.cloudfront.net/CIK-0000040704/0fd13703-8eed-4b60-b46c-b2b3199887dc.pdf) |
| General Mills | 10K 2020 | 127 | 0 | [link](https://s29.q4cdn.com/993087495/files/doc_downloads/2020/F20_10K_Final_07.01.2020.pdf) |
| General Mills | 10K 2022 | 127 | 8 | [link](https://d18rn0p25nwr6d.cloudfront.net/CIK-0000040704/e031af8c-f4fd-4350-9275-d3dbbec95c8c.pdf) |
| Johnson & Johnson | 10K 2022 | 151 | 0 | [link](https://johnsonandjohnson.gcs-web.com/static-files/9b012500-471a-4df9-93fc-6cee2b420678) |
| Johnson & Johnson | EARNINGS 2022 | 24 | 0 | [link](https://johnsonandjohnson.gcs-web.com/static-files/ca8c3ac2-15ab-4f8d-9693-f604d50be358) |
| Johnson & Johnson | 8K 2023 | 27 | 0 | [link](https://johnsonandjohnson.gcs-web.com/static-files/fa9ff302-f93d-450a-a73a-2ac9fb67d2ee) |
| Johnson & Johnson | EARNINGS 2023 | 24 | 0 | [link](https://johnsonandjohnson.gcs-web.com/static-files/6626623f-0619-46dc-b7b6-57568124c517) |
| JPMorgan | 10Q 2021 | 179 | 0 | [link](https://www.jpmorganchase.com/content/dam/jpmc/jpmorgan-chase-and-co/investor-relations/documents/quarterly-earnings/2021/1st-quarter/1q21-10-q.pdf) |
| JPMorgan | 10K 2022 | 382 | 1 | [link](https://www.jpmorganchase.com/content/dam/jpmc/jpmorgan-chase-and-co/investor-relations/documents/quarterly-earnings/2022/4th-quarter/corp-10k-2022.pdf) |
| JPMorgan | 10Q 2022 | 197 | 0 | [link](https://www.jpmorganchase.com/content/dam/jpmc/jpmorgan-chase-and-co/investor-relations/documents/quarterly-earnings/2022/2nd-quarter/corp-q2-2022.pdf) |
| JPMorgan | 10Q 2023 | 217 | 0 | [link](https://www.jpmorganchase.com/content/dam/jpmc/jpmorgan-chase-and-co/investor-relations/documents/quarterly-earnings/2023/2nd-quarter/CORP-Q2-2023.pdf) |
| Kraft Heinz | 10K 2019 | 152 | 1 | [link](https://ir.kraftheinzcompany.com/static-files/2d2e9a1f-a7bc-4c07-9e5e-77aa60be8f86) |
| Lockheed Martin | 10K 2020 | 132 | 0 | [link](https://investors.lockheedmartin.com/static-files/51bf9a09-5811-4f36-a5e4-fccaf8bfffea) |
| Lockheed Martin | 10K 2021 | 136 | 0 | [link](https://investors.lockheedmartin.com/static-files/9ea385e3-f89c-471a-a720-4dcda1279cec) |
| Lockheed Martin | 10K 2022 | 130 | 0 | [link](https://investors.lockheedmartin.com/static-files/3e78cba6-f0c4-48d0-b931-fc6137744c87) |
| MGM Resorts | 10K 2018 | 188 | 1 | [link](https://d18rn0p25nwr6d.cloudfront.net/CIK-0000789570/d1b055df-9e21-4013-a311-67c98e2eb16a.pdf) |
| MGM Resorts | 10K 2020 | 150 | 0 | [link](https://d18rn0p25nwr6d.cloudfront.net/CIK-0000789570/03692647-6ccc-4177-8ce9-13ac35692254.pdf) |
| MGM Resorts | 10K 2022 | 220 | 1 | [link](https://d18rn0p25nwr6d.cloudfront.net/CIK-0000789570/5e924681-e9c4-4bfb-95db-ef7c484303e7.pdf) |
| MGM Resorts | EARNINGS 2022 | 15 | 0 | [link](https://s22.q4cdn.com/513010314/files/doc_financials/2022/q4/r/MGM-Resorts-Exhibit-99.1.pdf) |
| MGM Resorts | 10Q 2023 | 62 | 1 | [link](https://d18rn0p25nwr6d.cloudfront.net/CIK-0000789570/e20e899f-c320-44ee-b5f9-c219e4585f49.pdf) |
| Microsoft | 10K 2016 | 121 | 1 | [link](https://microsoft.gcs-web.com/static-files/a779c4f1-d788-4890-83fb-633d198efe7e) |
| Microsoft | 10K 2023 | 116 | 3 | [link](https://microsoft.gcs-web.com/static-files/e2931fdb-9823-4130-b2a8-f6b8db0b15a9) |
| Netflix | 10K 2015 | 72 | 1 | [link](https://d18rn0p25nwr6d.cloudfront.net/CIK-0001065280/7c37ae9c-ace5-4ad5-ab02-6b5e82c5ff8f.pdf) |
| Netflix | 10K 2017 | 73 | 2 | [link](https://d18rn0p25nwr6d.cloudfront.net/CIK-0001065280/105c44c4-a362-4ed5-b606-78f512ff277c.pdf) |
| Nike | 10K 2018 | 97 | 1 | [link](https://d18rn0p25nwr6d.cloudfront.net/CIK-0000320187/3489b854-fa60-41a7-b8c3-8dc6b67534c0.pdf) |
| Nike | 10K 2019 | 104 | 0 | [link](https://d18rn0p25nwr6d.cloudfront.net/CIK-0000320187/76b92d86-75b3-4fa9-a754-e83395d63a46.pdf) |
| Nike | 10K 2021 | 109 | 0 | [link](https://d18rn0p25nwr6d.cloudfront.net/CIK-0000320187/702c5a98-3399-4049-aa9b-a159dd44826c.pdf) |
| Nike | 10K 2023 | 106 | 3 | [link](https://s1.q4cdn.com/806093406/files/doc_downloads/2023/414759-1-_5_Nike-NPS-Combo_Form-10-K_WR.pdf) |
| Paypal | 10K 2022 | 134 | 1 | [link](https://d18rn0p25nwr6d.cloudfront.net/CIK-0001633917/b562e712-8266-493c-8ae8-e28f93404d2f.pdf) |
| PepsiCo | 10K 2021 | 549 | 1 | [link](https://pepsico.gcs-web.com/static-files/a5a1d988-8e28-4dc7-ac4e-e6a2abfd0310) |
| PepsiCo | 10K 2022 | 503 | 0 | [link](https://pepsico.gcs-web.com/static-files/d051bdd6-c6d2-4814-826f-ece589b88d4c) |
| PepsiCo | 8K 2023 | 5 | 0 | [link](https://pepsico.gcs-web.com/static-files/718629be-2463-4b54-bba3-5e0e776e7d0c) |
| PepsiCo | 8K 2023 | 172 | 1 | [link](https://pepsico.gcs-web.com/static-files/bcd1012b-77b8-4ac0-8b28-5e0a7c686f4e) |
| PepsiCo | EARNINGS 2023 | 16 | 0 | [link](https://investors.pepsico.com/docs/default-source/investors/q1-2023/q1-2023-earnings-release_wfvmt94lzqbm92aw.pdf?sfvrsn=5db72450_4) |
| Pfizer | 10K 2021 | 143 | 1 | [link](https://d18rn0p25nwr6d.cloudfront.net/CIK-0000078003/fa35a206-5bac-4a7a-9571-1e194b4436b5.pdf) |
| Pfizer | 10Q 2023 | 72 | 2 | [link](https://d18rn0p25nwr6d.cloudfront.net/CIK-0000078003/c7518e4a-3aaf-4987-ae85-27460d0f526c.pdf) |
| Ulta Beauty | 10K 2023 | 105 | 0 | [link](https://www.ulta.com/investor/sec-filings/annual-reports/content/0001558370-23-004581/0001558370-23-004581.pdf) |
| Ulta Beauty | EARNINGS 2023 | 9 | 0 | [link](https://d1io3yog0oux5.cloudfront.net/_237c8bef5f763d3c6c3a0d12f008caba/ulta/news/2023-03-09_Ulta_Beauty_Announces_Fourth_Quarter_Fiscal_2022_164.pdf) |
| Verizon | 10K 2021 | 120 | 2 | [link](https://www.verizon.com/about/sites/default/files/2021-Annual-Report-on-Form-10-K.pdf) |
| Verizon | 10K 2022 | 124 | 3 | [link](https://www.verizon.com/about/sites/default/files/2022-Annual-Report-on-Form-10K.pdf) |
| Walmart | 10K 2018 | 304 | 4 | [link](https://d18rn0p25nwr6d.cloudfront.net/CIK-0000104169/a25e7acb-aa07-49f3-8c0c-0c69e5a8d372.pdf) |
| Walmart | 10K 2019 | 155 | 29 | [link](https://d18rn0p25nwr6d.cloudfront.net/CIK-0000104169/b23b2787-eb44-4e0b-82bd-fca01f140a3e.pdf) |
| Walmart | 10K 2020 | 170 | 3 | [link](https://d18rn0p25nwr6d.cloudfront.net/CIK-0000104169/af5415d9-0e07-4ba1-a6cc-bb3058a7f4e8.pdf) |

## Second corpus: India public finance (unseen test set)

A set the system was never tuned on, mixing modern digital documents with photocopied ones from the 1950s-80s.
`scripts/get-sample.sh` downloads it into `data/testset/india-finance/`; `demo/india-finance.tsv` holds the
hand-checked questions (`demo/check.py`).

| Document | Source | Pages | Scanned |
|---|---|---:|---:|
| Budget Speech 2026-27 | indiabudget.gov.in | 65 | 2 |
| Budget at a Glance 2026-27 | indiabudget.gov.in | 25 | 1 |
| Receipt Budget 2026-27 | indiabudget.gov.in | 104 | 3 |
| Expenditure Budget 2026-27 | indiabudget.gov.in | 349 | 2 |
| Memorandum explaining the Finance Bill 2026 | indiabudget.gov.in | 100 | 3 |
| Economic Survey 2025-26 | indiabudget.gov.in | 740 | 15 |
| RBI Report on Currency and Finance 1958-59 | Internet Archive (Digital Library of India) | 298 | 298 |
| Administrative Reforms Commission: Report on the RBI | Internet Archive | 50 | 10 |
| Estimates Committee, 47th Report (1987) | Internet Archive (Lok Sabha digital library) | 42 | 2 |
| Committee report, 36th Report (1975) | Internet Archive (Lok Sabha digital library) | 43 | 0 |
| **Total** | | **1,816** | **336** |

"Scanned" counts pages with no usable text layer (under 50 characters), which veritas OCRs. Several archive
scans carry an old OCR layer and count as digital. The bilingual budget documents use a legacy Hindi font
encoding, so their Hindi text extracts as noise; the English text is clean.
