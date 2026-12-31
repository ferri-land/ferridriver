Feature: What a page says

  Scenario: The page as Markdown
    Given I am on "/corpus/guide.html"
    Then the page should read:
      """
      3. Open
         - Nested one
         - Nested two
      """
    And the element "h1" should read:
      """
      # Pump *guide*
      """
    And I take the page as Markdown

  Scenario: Typed data
    Given I am on "/corpus/shop.html"
    When I remember this data of the page as "price":
      """
      { "selector": ".card >> nth=2 >> .price", "type": "number", "required": true }
      """
    And I remember this data of the page as "names":
      """
      [".card h3"]
      """
    And I am on "/forms.html"
    And I fill the "Full Name" field with "$price $names"
    Then the "Full Name" field should have the value "1019.99 [\"Steel kettle 1.7 l\",\"Glass kettle 1 l\",\"Travel kettle\"]"
