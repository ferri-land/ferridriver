Feature: Cookies

  Background:
    Given I am on "/example-domain.html"

  Scenario: A cookie is sent with requests
    Given the cookie "flavour" is "oatmeal"
    When I send a GET request to "/_api/get"
    Then the response should contain "flavour=oatmeal"
    And the cookie "flavour" should be "oatmeal"

  Scenario: Clear them all
    Given the cookie "a" is "1"
    And the cookie "b" is "2"
    When I clear my cookies
    Then there should be no cookie "a"
    And there should be no cookie "b"
